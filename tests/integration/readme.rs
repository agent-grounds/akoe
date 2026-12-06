//! `README.md`'s Run block, run as a person pastes it: it starts `akoed` in
//! the background and asks it for `status`, which must answer however long
//! `akoed` takes to open its sockets (§AR-testing.9.4).
//!
//! The block runs in a temporary directory in place of `/tmp/akoe`, with the
//! built binaries in place of `target/debug/`, and `akoed` held back a moment
//! before it starts, as a daemon with stores to recover is held. It runs once
//! in a fresh directory and once where an `akoed` killed with `SIGKILL` left
//! its sockets behind.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use akoe_rpc::{AKOE_SOCKET_DIR, Socket, SocketDir};
use akoe_testkit::akoed::{Binaries, HOME_ENV};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// How long, in seconds, `akoed` is held back before it starts.
const HELD_BACK: &str = "1";

/// How long the block may take before the test gives up on it.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The first fenced block in `README.md`'s `## Run` section.
fn run_block(readme: &str) -> String {
    let section: Vec<&str> = readme
        .lines()
        .skip_while(|l| l.trim_end() != "## Run")
        .skip(1)
        .take_while(|l| !l.starts_with("## "))
        .collect();
    let mut fenced = section.iter().skip_while(|l| !l.starts_with("```"));
    assert!(fenced.next().is_some(), "README.md's `## Run` has no block");
    fenced
        .take_while(|l| !l.starts_with("```"))
        .map(|l| format!("{l}\n"))
        .collect()
}

#[test]
fn the_readme_run_block_answers_status_however_long_akoed_takes_to_start() {
    // §AR-testing.9.4: `akoed &` returns before the sockets open, and they open last.
    run_the_block(false);
}

#[test]
fn the_readme_run_block_answers_status_where_a_killed_akoed_left_its_sockets() {
    // §AR-testing.9.4: a killed akoed's sockets stay until the next one binds, last.
    run_the_block(true);
}

/// Runs the Run block and checks that `akoe status` answered. With `stale`,
/// an `akoed` first runs on the block's home and socket directory and is
/// killed, as a crash ends it, leaving its three sockets with nothing
/// answering on them.
fn run_the_block(stale: bool) {
    let readme = fs::read_to_string(Path::new(ROOT).join("README.md")).unwrap();
    let block = run_block(&readme);
    for part in [
        "/tmp/akoe",
        "target/debug/akoed &",
        "target/debug/akoe status",
    ] {
        assert!(
            block.contains(part),
            "the Run block has no `{part}`:\n{block}"
        );
    }

    let bin = Binaries::locate().expect("the test binaries are built");
    let dir = tempfile::Builder::new()
        .prefix("akoe-readme")
        .tempdir()
        .unwrap();
    let shims = dir.path().join("bin");
    fs::create_dir(&shims).unwrap();
    std::os::unix::fs::symlink(&bin.akoe, shims.join("akoe")).unwrap();
    let akoed = shims.join("akoed");
    let held = format!(
        "#!/bin/sh\nsleep {HELD_BACK}\nexec '{}' \"$@\"\n",
        bin.akoed.display()
    );
    fs::write(&akoed, held).unwrap();
    fs::set_permissions(&akoed, fs::Permissions::from_mode(0o755)).unwrap();

    if stale {
        let akoe = dir.path().join("akoe");
        kill_an_akoed(&bin.akoed, &akoe.join("home"), &akoe.join("run"));
    }

    let script = block
        .replace("/tmp/akoe", &dir.path().join("akoe").display().to_string())
        .replace("target/debug/", &format!("{}/", shims.display()));
    // After the block, the akoed it started is stopped, and status's exit kept.
    let script = format!("{script}status=$?\nkill \"$!\" 2>/dev/null\nwait\nexit \"$status\"\n");
    let stdout = dir.path().join("stdout");
    let stderr = dir.path().join("stderr");
    let mut child = Command::new("bash")
        .args(["-c", &script])
        .env_remove("AKOE_HOME")
        .env_remove("AKOE_SOCKET_DIR")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(fs::File::create(&stdout).unwrap())
        .stderr(fs::File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if started.elapsed() > TIMEOUT {
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Whatever the block left running, in its process group, goes with it.
    let _ = Command::new("bash")
        .args(["-c", &format!("kill -KILL -- -{} 2>/dev/null", child.id())])
        .status();
    let _ = child.wait();

    let out = fs::read_to_string(&stdout).unwrap();
    let err = fs::read_to_string(&stderr).unwrap();
    let status = status.unwrap_or_else(|| panic!("the Run block ran past {TIMEOUT:?}: {err}"));
    assert!(
        status.success(),
        "the Run block ended {status}:\n{script}\nstdout: {out}\nstderr: {err}"
    );
    let answer: serde_json::Value =
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("akoe status printed {out:?}: {e}"));
    assert_eq!(answer["accounts"], serde_json::json!([]), "{out}");
}

/// Starts `akoed` on `home` and `run`, waits for its three sockets, and kills
/// it with `SIGKILL`: only a graceful stop removes the sockets, so they stay,
/// and nothing answers on them (§AR-overview.2.1).
fn kill_an_akoed(akoed: &Path, home: &Path, run: &Path) {
    let sockets = SocketDir::new(run);
    let mut child = Command::new(akoed)
        .env(HOME_ENV, home)
        .env(AKOE_SOCKET_DIR, run)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !Socket::ALL.iter().all(|s| sockets.path(*s).exists()) {
        let exited = child.try_wait().unwrap();
        if exited.is_some() || started.elapsed() > TIMEOUT {
            let _ = child.kill();
            panic!("akoed opened no sockets in {run:?}: {exited:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    for socket in Socket::ALL {
        let path = sockets.path(socket);
        assert!(path.exists(), "a killed akoed left no {path:?}");
        assert!(UnixStream::connect(&path).is_err(), "{path:?} answers");
    }
}
