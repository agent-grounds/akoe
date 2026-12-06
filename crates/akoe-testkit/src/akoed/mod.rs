//! A temporary `akoed`: the built daemon, with the `fake-network` and
//! `fault-injection` features, in a temporary home and socket directory as the
//! test's own user, driven through `akoe-forge` and `akoe` as ephor and
//! programs drive it (§AR-testing.4, §AR-testing.4.1, §AR-testing.5).
//!
//! The test writes the configuration ([`Akoed::write_config`]) and, for an
//! account on the fake network, its fake directory ([`Akoed::fake`]), which
//! `akoed` follows: commands in, records out. [`Akoed::start`] waits until the
//! three sockets are open, which `akoed` does last, after recovery
//! (§AR-overview.5). [`Akoed::stop`], [`Akoed::kill`] and
//! [`Akoed::restart`] end it as a service manager, `SIGKILL` or a kill point
//! would, and [`Akoed::log`] reads everything it wrote to stderr across every
//! run. The binaries are found next to the test executable, where
//! `cargo test --workspace` builds them ([`Binaries`]).

mod binaries;
mod fake;

pub use binaries::{BIN_DIR_ENV, Binaries};
pub use fake::FakeAccount;

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use akoe_rpc::{AKOE_SOCKET_DIR, Client, Socket, SocketDir};

/// The environment variable naming `akoed`'s home (§AR-testing.4.1).
pub const HOME_ENV: &str = "AKOE_HOME";

/// The environment variable naming the kill point (§AR-testing.5).
pub const KILL_ENV: &str = "AKOE_KILL_AT";

/// How long [`Akoed::start`] waits for the sockets.
pub const START_TIMEOUT: Duration = Duration::from_secs(30);

/// Why the harness could not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    /// A file or process operation failed.
    #[error("{0}")]
    Io(#[from] io::Error),
    /// A binary is missing or was built without the test features.
    #[error("{0}")]
    Binary(String),
    /// `akoed` exited before its sockets opened.
    #[error("akoed exited before its sockets opened ({status}); its log:\n{log}")]
    Exited {
        /// How it ended.
        status: ExitStatus,
        /// What it wrote to stderr.
        log: String,
    },
    /// The sockets did not open in time.
    #[error("akoed did not open its sockets within {0:?}")]
    Timeout(Duration),
}

/// One temporary `akoed` and its files; dropped, it kills the daemon and
/// removes them.
#[derive(Debug)]
pub struct Akoed {
    home: tempfile::TempDir,
    sockets: tempfile::TempDir,
    bin: Binaries,
    child: Option<Child>,
    log: PathBuf,
    runs: usize,
    stale: Vec<Option<(u64, i64, i64)>>,
}

impl Akoed {
    /// A daemon not yet started, with an empty configuration, using the
    /// binaries next to the test executable.
    pub fn new() -> Result<Self, HarnessError> {
        Self::with_binaries(Binaries::locate()?)
    }

    /// A daemon not yet started, using `bin`.
    pub fn with_binaries(bin: Binaries) -> Result<Self, HarnessError> {
        let home = tempfile::Builder::new().prefix("akoe-home").tempdir()?;
        // A short path: a socket's path has a limit near 108 bytes.
        let sockets = tempfile::Builder::new().prefix("akoe-run").tempdir()?;
        let log = home.path().join("akoed.log");
        Ok(Self {
            home,
            sockets,
            bin,
            child: None,
            log,
            runs: 0,
            stale: Vec::new(),
        })
    }

    /// The home, `AKOE_HOME`.
    pub fn home(&self) -> &Path {
        self.home.path()
    }

    /// The socket directory, `AKOE_SOCKET_DIR`.
    pub fn socket_dir(&self) -> SocketDir {
        SocketDir::new(self.sockets.path())
    }

    /// The binaries this harness runs.
    pub fn binaries(&self) -> &Binaries {
        &self.bin
    }

    /// `~/.config/akoe` under the home (§FS-privacy.2.1).
    pub fn config_dir(&self) -> PathBuf {
        self.home().join(".config").join("akoe")
    }

    /// An account's record directory, `~/.local/state/akoe/<account>`.
    pub fn record_dir(&self, account: &str) -> PathBuf {
        self.home()
            .join(".local")
            .join("state")
            .join("akoe")
            .join(account)
    }

    /// An account's store file.
    pub fn store_path(&self, account: &str) -> PathBuf {
        self.record_dir(account).join("store.sqlite")
    }

    /// An account's secrets directory, `~/.secrets/akoe/<account>`.
    pub fn secrets_dir(&self, account: &str) -> PathBuf {
        self.home().join(".secrets").join("akoe").join(account)
    }

    /// Writes `akoe.toml` with `main` and each `<name>.toml`, replacing the
    /// configuration directory's files (§FS-privacy.2.1.1).
    pub fn write_config(&self, main: &str, accounts: &[(&str, &str)]) -> io::Result<()> {
        let dir = self.config_dir();
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("akoe.toml"), main)?;
        for (name, text) in accounts {
            fs::write(dir.join(format!("{name}.toml")), text)?;
        }
        Ok(())
    }

    /// Puts `account` on the fake network, steered through its directory
    /// under the home, which `akoed` follows from its next start
    /// (§AR-testing.4.1).
    pub fn fake(&self, account: &str) -> io::Result<FakeAccount> {
        FakeAccount::create(self.home().join("fake").join(account))
    }

    /// Starts `akoed` and waits until its three sockets are open.
    pub fn start(&mut self) -> Result<(), HarnessError> {
        self.start_with(&[])
    }

    /// Starts `akoed` with `env` added, such as `AKOE_KILL_AT`, and waits
    /// until its sockets are open.
    pub fn start_with(&mut self, env: &[(&str, &str)]) -> Result<(), HarnessError> {
        self.spawn(env)?;
        self.wait_ready()
    }

    /// Starts `akoed` with `env` added, without waiting for its sockets.
    pub fn spawn(&mut self, env: &[(&str, &str)]) -> Result<(), HarnessError> {
        if self.child.is_some() {
            self.stop()?;
        }
        self.runs += 1;
        // Sockets a killed daemon left stay until the new one replaces them.
        self.stale = self.socket_inodes();
        let stderr = self.log_file()?;
        let mut cmd = Command::new(&self.bin.akoed);
        cmd.env(HOME_ENV, self.home())
            .env(AKOE_SOCKET_DIR, self.sockets.path())
            .env_remove(KILL_ENV)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr);
        for (k, v) in env {
            cmd.env(k, v);
        }
        self.child = Some(cmd.spawn()?);
        Ok(())
    }

    fn log_file(&self) -> io::Result<File> {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)?;
        io::Write::write_all(&mut f, format!("--- run {}\n", self.runs).as_bytes())?;
        Ok(f)
    }

    /// Each socket file's inode and change time, which a new socket differs in.
    fn socket_inodes(&self) -> Vec<Option<(u64, i64, i64)>> {
        let sockets = self.socket_dir();
        Socket::ALL
            .iter()
            .map(|s| {
                let m = fs::metadata(sockets.path(*s)).ok()?;
                Some((m.ino(), m.ctime(), m.ctime_nsec()))
            })
            .collect()
    }

    /// Waits until the three sockets are open, or `akoed` exits: each socket
    /// path is there, and is not one a killed daemon left.
    pub fn wait_ready(&mut self) -> Result<(), HarnessError> {
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            let now = self.socket_inodes();
            let fresh = now
                .iter()
                .zip(&self.stale)
                .all(|(n, old)| n.is_some() && n != old);
            if fresh {
                return Ok(());
            }
            if let Some(status) = self.try_exit()? {
                return Err(HarnessError::Exited {
                    status,
                    log: self.log(),
                });
            }
            if Instant::now() > deadline {
                return Err(HarnessError::Timeout(START_TIMEOUT));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The running `akoed`'s process id, for a test that signals it without
    /// waiting, as [`Self::stop`] does.
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// Whether `akoed` is running.
    pub fn is_running(&mut self) -> bool {
        matches!(self.try_exit(), Ok(None)) && self.child.is_some()
    }

    fn try_exit(&mut self) -> io::Result<Option<ExitStatus>> {
        let Some(child) = self.child.as_mut() else {
            return Ok(None);
        };
        let status = child.try_wait()?;
        if status.is_some() {
            self.child = None;
        }
        Ok(status)
    }

    /// Waits up to `timeout` for `akoed` to exit on its own, as it does at a
    /// kill point (§AR-testing.5); none if it is still running.
    pub fn wait_exit(&mut self, timeout: Duration) -> io::Result<Option<ExitStatus>> {
        let deadline = Instant::now() + timeout;
        while self.child.is_some() {
            if let Some(status) = self.try_exit()? {
                return Ok(Some(status));
            }
            if Instant::now() > deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(None)
    }

    /// Stops `akoed` as its service manager would, with `SIGTERM`, and waits.
    pub fn stop(&mut self) -> io::Result<Option<ExitStatus>> {
        let Some(child) = self.child.as_mut() else {
            return Ok(None);
        };
        Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()?;
        let status = child.wait()?;
        self.child = None;
        Ok(Some(status))
    }

    /// Kills `akoed` with `SIGKILL`, as a power cut would end it, and waits.
    pub fn kill(&mut self) -> io::Result<Option<ExitStatus>> {
        let Some(mut child) = self.child.take() else {
            return Ok(None);
        };
        child.kill()?;
        child.wait().map(Some)
    }

    /// Stops `akoed` and starts it again.
    pub fn restart(&mut self) -> Result<(), HarnessError> {
        self.stop()?;
        self.start()
    }

    /// Everything `akoed` wrote to stderr, across every run.
    pub fn log(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// A protocol client of this daemon's sockets.
    pub fn client(&self) -> Client {
        Client::new(self.socket_dir()).with_timeout(Duration::from_secs(60))
    }

    /// Runs `akoe-forge` with `args`, writing `stdin`, as ephor runs it.
    pub fn forge(&self, args: &[&str], stdin: &str) -> io::Result<Output> {
        self.run(&self.bin.forge, args, Some(stdin))
    }

    /// Runs `akoe` with `args`, writing `stdin` where given, as a program or
    /// a person runs it.
    pub fn akoe(&self, args: &[&str], stdin: Option<&str>) -> io::Result<Output> {
        self.run(&self.bin.akoe, args, stdin)
    }

    fn run(&self, exe: &Path, args: &[&str], stdin: Option<&str>) -> io::Result<Output> {
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .env(AKOE_SOCKET_DIR, self.sockets.path())
            .env(HOME_ENV, self.home())
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            // A program may exit before it reads its input, as on a usage error; what it
            // printed and its exit are the answer, so a closed pipe is no harness failure.
            match io::Write::write_all(&mut pipe, text.as_bytes()) {
                Err(e) if e.kind() != io::ErrorKind::BrokenPipe => return Err(e),
                _ => {}
            }
        }
        child.wait_with_output()
    }
}

impl Drop for Akoed {
    fn drop(&mut self) {
        let _ = self.kill();
    }
}
