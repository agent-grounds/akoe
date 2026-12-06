//! The user split, installed for real: the packaging under `packaging/` in a
//! systemd container, `akoed` started by its unit as Akoe's own user, each
//! socket's owner, group and mode checked, and the owner, a stranger and
//! Akoe's user each let in or kept out by them (§FS-privacy.2.2,
//! §FS-privacy.2.1, §FS-interfaces.4.5). The owner is put in both groups by
//! hand, as the install's last step, and finds nothing paired (§FS-loop.1.1).
//!
//! It runs only with `AKOE_INSTALL_TESTS=1`, and needs `podman` and an image
//! with systemd and a C library no older than the build host's:
//! `AKOE_INSTALL_IMAGE`, Oracle Linux 10 unless set. `AKOE_INSTALL_PODMAN_ARGS`
//! adds podman's global options, such as `--root` for a store of its own. The
//! binaries are the ones `cargo test --workspace` built. The users are
//! synthetic.

use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use akoe_testkit::akoed::Binaries;

/// The environment variable that turns the install test on.
const ENABLE: &str = "AKOE_INSTALL_TESTS";

/// The environment variable naming the image to install in.
const IMAGE_ENV: &str = "AKOE_INSTALL_IMAGE";

/// The environment variable holding podman's global options.
const PODMAN_ARGS_ENV: &str = "AKOE_INSTALL_PODMAN_ARGS";

const IMAGE: &str = "container-registry.oracle.com/os/oraclelinux:10";

/// Each packaging file and where a package installs it.
const FILES: [(&str, &str); 3] = [
    (
        "systemd/akoed.service",
        "/usr/lib/systemd/system/akoed.service",
    ),
    ("sysusers.d/akoe.conf", "/usr/lib/sysusers.d/akoe.conf"),
    ("tmpfiles.d/akoe.conf", "/usr/lib/tmpfiles.d/akoe.conf"),
];

/// A container running systemd, stopped and removed when dropped.
struct Container(String);

impl Container {
    fn boot(image: &str) -> Self {
        let out = podman(&["run", "-d", "--rm", "--systemd=always", image, "/sbin/init"]);
        assert!(out.status.success(), "podman run: {out:?}");
        let c = Self(String::from_utf8_lossy(&out.stdout).trim().to_owned());
        c.until("systemd is up", |c| {
            let state = c.sh("systemctl is-system-running || true").1;
            ["running", "degraded"].contains(&state.trim())
        });
        c
    }

    fn copy(&self, from: &Path, to: &str) {
        let target = format!("{}:{to}", self.0);
        let out = podman(&["cp", from.to_str().unwrap(), &target]);
        assert!(out.status.success(), "podman cp {from:?}: {out:?}");
    }

    /// Runs `script` as root in the container: its exit, stdout and stderr.
    fn sh(&self, script: &str) -> (i32, String, String) {
        let out = podman(&["exec", &self.0, "bash", "-c", script]);
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// Runs `script`, which must succeed, and answers its stdout.
    fn ok(&self, script: &str) -> String {
        let (code, out, err) = self.sh(script);
        assert_eq!(code, 0, "{script}:\n{out}{err}\n{}", self.journal());
        out
    }

    fn journal(&self) -> String {
        self.sh("journalctl -u akoed --no-pager | tail -20").1
    }

    fn until(&self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        let _ = podman(&["stop", "-t", "2", &self.0]);
    }
}

/// Runs `podman` with the global options `AKOE_INSTALL_PODMAN_ARGS` gives,
/// such as a store of the test's own, before `args`.
fn podman(args: &[&str]) -> Output {
    let global = std::env::var(PODMAN_ARGS_ENV).unwrap_or_default();
    Command::new("podman")
        .args(global.split_whitespace())
        .args(args)
        .output()
        .expect("podman runs")
}

#[test]
fn the_packaging_creates_akoe_s_user_its_groups_and_sockets_with_their_modes() {
    // §FS-privacy.2.2: read for akoe-read, send for akoe-send, admin for Akoe's user alone.
    if std::env::var(ENABLE).as_deref() != Ok("1") {
        akoe_testkit::skip::say(format_args!(
            "skipped: set {ENABLE}=1 to install into a container"
        ));
        return;
    }
    let image = std::env::var(IMAGE_ENV).unwrap_or_else(|_| IMAGE.to_owned());
    let bin = Binaries::locate().expect("the test binaries are built");
    let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging");
    let c = Container::boot(&image);
    for exe in [&bin.akoed, &bin.akoe, &bin.forge] {
        let name = exe.file_name().unwrap().to_str().unwrap();
        c.copy(exe, &format!("/usr/bin/{name}"));
    }
    for (file, to) in FILES {
        c.copy(&packaging.join(file), to);
    }
    c.ok("systemd-sysusers && systemd-tmpfiles --create /usr/lib/tmpfiles.d/akoe.conf");
    c.ok("systemctl daemon-reload && systemctl start akoed");
    c.until("the sockets", |c| {
        c.sh("test -S /run/akoe/read.sock -a -S /run/akoe/send.sock -a -S /run/akoe/admin.sock")
            .0
            == 0
    });
    assert_eq!(c.ok("systemctl show -p User --value akoed").trim(), "akoe");
    let made = c.ok(
        "stat -c '%n %U %G %a' /run/akoe /run/akoe/read.sock /run/akoe/send.sock \
         /run/akoe/admin.sock /var/lib/akoe /var/lib/akoe/.config/akoe",
    );
    assert_eq!(
        made.lines().collect::<Vec<_>>(),
        [
            "/run/akoe akoe akoe 755",
            "/run/akoe/read.sock akoe akoe-read 660",
            "/run/akoe/send.sock akoe akoe-send 660",
            "/run/akoe/admin.sock akoe akoe 600",
            "/var/lib/akoe akoe akoe 700",
            "/var/lib/akoe/.config/akoe akoe akoe 700",
        ]
    );
    // akoed runs as akoe, which the sysusers file put in both groups.
    let pid = c.ok("systemctl show -p MainPID --value akoed");
    let user = c.ok(&format!("ps -o user= -p {}", pid.trim()));
    assert_eq!(user.trim(), "akoe");
    let groups = c.ok("id -nG akoe");
    for g in ["akoe", "akoe-read", "akoe-send"] {
        assert!(groups.split_whitespace().any(|x| x == g), "{groups}");
    }
    c.ok("useradd -m owner && useradd -m -G akoe-read reader && useradd -m stranger");
    // §FS-loop.1.1: the package cannot name the owner, who is put in both groups by hand.
    c.ok("usermod -aG akoe-read,akoe-send owner");
    let groups = c.ok("runuser -u owner -- id -nG");
    for g in ["akoe-read", "akoe-send"] {
        assert!(groups.split_whitespace().any(|x| x == g), "{groups}");
    }
    // §FS-loop.1.1: nothing is paired yet, and status says so as indented JSON.
    let (code, out, err) = c.sh("runuser -u owner -- akoe status");
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "{\n  \"accounts\": []\n}\n", "{err}");
    // The owner reads; Akoe's admin socket refuses it and says how to run it.
    let (code, _, err) = c.sh("runuser -u owner -- akoe retire mail-me:k1");
    assert_eq!(code, 69, "{err}");
    assert_eq!(
        err.trim_end(),
        "akoe: /run/akoe/admin.sock: permission denied; run it as sudo -u akoe akoe retire \
         mail-me:k1"
    );
    // A reader alone cannot send, and a stranger cannot read.
    let send = "printf x > /tmp/body && runuser -u reader -- akoe send --account mail-me \
                --as rhei --key k --to bo@example.com --body-file /tmp/body";
    let (code, _, err) = c.sh(send);
    assert_eq!(code, 69, "{err}");
    assert!(
        err.starts_with("akoe: /run/akoe/send.sock: permission denied"),
        "{err}"
    );
    let (code, _, err) = c.sh("runuser -u stranger -- akoe status");
    assert_eq!(code, 69, "{err}");
    assert!(
        err.starts_with("akoe: /run/akoe/read.sock: permission denied"),
        "{err}"
    );
    // Akoe's own user reaches the admin socket, as `sudo -u akoe` does.
    assert_eq!(
        c.sh("runuser -u akoe -- akoe reload").0,
        0,
        "{}",
        c.journal()
    );
    // Stopped by its unit, akoed takes its sockets away.
    c.ok("systemctl stop akoed");
    assert_ne!(c.sh("test -e /run/akoe/read.sock").0, 0);
}

#[test]
fn an_install_with_its_switch_unset_says_it_skipped_beside_its_ok() {
    // §FS-privacy.2.2: a split never installed is never read as proven, even in a plain run.
    let test = "programs::install::the_packaging_creates_akoe_s_user_its_groups_and_sockets_with_their_modes";
    let shown = akoe_testkit::skip::rerun(test, &[ENABLE]);
    assert!(
        shown.contains("skipped: set AKOE_INSTALL_TESTS=1 to install into a container"),
        "{shown}"
    );
}
