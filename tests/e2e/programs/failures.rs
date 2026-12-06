//! What `akoe` and `akoe-forge` print and exit when they cannot be answered:
//! `akoed` not running, a socket whose permissions refuse the caller, a
//! request on the wrong socket, an answer that cannot be read, and usage
//! errors (§FS-interfaces.4.5, §FS-interfaces.1.1.1).

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};

use akoe_rpc::{Method, Socket};
use akoe_testkit::ephor;
use akoe_testkit::stub::StubDaemon;

use super::{ACCOUNT, Ran, Session};

fn chmod(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Runs `exe` with `args` against the sockets in `dir`, writing `stdin`.
fn run_in(dir: &Path, exe: &Path, args: &[&str], stdin: &str) -> Ran {
    let mut child = Command::new(exe)
        .args(args)
        .env("AKOE_SOCKET_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    std::io::Write::write_all(&mut pipe, stdin.as_bytes()).unwrap();
    drop(pipe);
    let o = child.wait_with_output().unwrap();
    Ran {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&o.stdout).into_owned(),
        err: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// Whether the test runs as root, whom no socket's permissions refuse.
fn root() -> bool {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find(|l| l.starts_with("Uid:"))
        .and_then(|l| l.split_whitespace().nth(2))
        == Some("0")
}

#[test]
fn akoed_not_running_exits_69_naming_the_socket_and_the_system_s_reason() {
    // §FS-interfaces.4.5: `akoe: <socket>: <the system's reason>`, exit 69.
    let mut s = Session::new();
    let sockets = s.d.socket_dir();
    let read = sockets.path(Socket::Read);
    let send = sockets.path(Socket::Send);
    let ran = s.akoe(&["status"]);
    assert_eq!(ran.code, 69, "{ran:?}");
    assert_eq!(
        ran.line(),
        format!("akoe: {}: no such file or directory", read.display())
    );
    let ran = s.send_lead("lead-1", "One sack.");
    assert_eq!(ran.code, 69, "{ran:?}");
    assert_eq!(
        ran.line(),
        format!("akoe: {}: no such file or directory", send.display())
    );
    let forge = s.forge("messages", &ephor::messages(&s.block(), ""));
    assert_eq!(forge.code, 69, "{forge:?}");
    assert!(forge.line().starts_with("mail-sourcing: "), "{forge:?}");
    // Killed, akoed leaves its sockets, and nothing listens on them.
    s.d.start().unwrap();
    s.d.kill().unwrap();
    let ran = s.akoe(&["wait", "--account", ACCOUNT, "--after", ""]);
    assert_eq!(ran.code, 69, "{ran:?}");
    assert_eq!(
        ran.line(),
        format!("akoe: {}: connection refused", read.display())
    );
}

#[test]
fn a_socket_whose_permissions_refuse_the_caller_says_to_run_it_as_akoe() {
    // §FS-interfaces.4.5, §FS-interfaces.1.1.1: permission denied, never connection refused.
    if root() {
        akoe_testkit::skip::say("skipped: no socket's permissions refuse root");
        return;
    }
    let s = Session::new().started();
    let sockets = s.d.socket_dir();
    let admin = sockets.path(Socket::Admin);
    chmod(&admin, 0o000);
    let ran = s.akoe(&["retire", "mail-sourcing:k1"]);
    assert_eq!(ran.code, 69, "{ran:?}");
    assert_eq!(
        ran.line(),
        format!(
            "akoe: {}: permission denied; run it as sudo -u akoe akoe retire mail-sourcing:k1",
            admin.display()
        )
    );
    let ran = s.akoe(&["resolve", ACCOUNT, "1", "not-sent"]);
    assert!(
        ran.line()
            .ends_with("run it as sudo -u akoe akoe resolve mail-sourcing 1 not-sent"),
        "the same arguments: {ran:?}"
    );
    let read = sockets.path(Socket::Read);
    chmod(&read, 0o000);
    let forge = s.forge("messages", &ephor::messages(&s.block(), ""));
    assert_eq!(forge.code, 69, "{forge:?}");
    assert_eq!(
        forge.line(),
        format!(
            "mail-sourcing: cannot connect to akoed at {}: permission denied",
            read.display()
        )
    );
    assert!(!forge.err.contains("connection refused"), "{forge:?}");
    chmod(&read, 0o660);
    chmod(&admin, 0o600);
    assert_eq!(
        s.akoe(&["status"]).code,
        0,
        "the modes give the access back"
    );
}

#[test]
fn a_request_on_the_wrong_socket_exits_77_and_through_akoe_forge_70() {
    // §FS-interfaces.4.5: `akoe: <message>`, exit 77; §FS-interfaces.1.1.1: akoe-forge exits 70.
    let s = Session::new().started();
    let sockets = s.d.socket_dir();
    // A site that linked each socket's path to another of akoed's sockets.
    let crossed = tempfile::Builder::new().prefix("akoe-x").tempdir().unwrap();
    let links = [
        (Socket::Read, Socket::Admin),
        (Socket::Send, Socket::Read),
        (Socket::Admin, Socket::Send),
    ];
    for (name, to) in links {
        symlink(sockets.path(to), crossed.path().join(name.file_name())).unwrap();
    }
    let bin = s.d.binaries();
    let ran = run_in(crossed.path(), &bin.akoe, &["status"], "");
    assert_eq!(ran.code, 77, "{ran:?}");
    assert!(ran.line().starts_with("akoe: "), "{ran:?}");
    let ran = run_in(crossed.path(), &bin.akoe, &["release-restore", ACCOUNT], "");
    assert_eq!(ran.code, 77, "{ran:?}");
    let request = ephor::messages(&s.block(), "").to_string();
    let forge = run_in(crossed.path(), &bin.forge, &["messages"], &request);
    assert_eq!(forge.code, 70, "{forge:?}");
    assert!(forge.line().starts_with("mail-sourcing: "), "{forge:?}");
}

#[test]
fn an_answer_akoe_forge_cannot_read_exits_70_and_a_close_before_any_answer_69() {
    // §FS-interfaces.1.1.1: an answer cut off part way through stays one akoe-forge cannot read.
    let s = Session::new();
    let peer = StubDaemon::start().unwrap();
    let begun = b"{\"ok\":[{\"id\":\"k1\",\"title\":\"Order 12\"";
    peer.bytes(Method::Messages, begun);
    peer.bytes(
        Method::Messages,
        b"{\"ok\":[{\"id\":\"k1\",\"title\":\"\xff\"}]}\n",
    );
    let long = "\u{20ac}".repeat(64 * 1024 * 1024 / 3 + 1);
    peer.bytes(Method::Messages, long.as_bytes());
    peer.silent(Method::Messages);
    let request = ephor::messages(&s.block(), "").to_string();
    let forge = || run_in(peer.path(), &s.d.binaries().forge, &["messages"], &request);
    let cut = forge();
    assert_eq!(cut.code, 70, "{cut:?}");
    assert_eq!(
        cut.line(),
        format!(
            "mail-sourcing: akoed's answer cannot be read: akoed's answer was cut off after {} bytes",
            begun.len()
        )
    );
    let garbled = forge();
    assert_eq!(garbled.code, 70, "{garbled:?}");
    assert!(
        garbled
            .line()
            .starts_with("mail-sourcing: akoed's answer cannot be read: "),
        "{garbled:?}"
    );
    // The most akoe-forge reads of one line, cut inside a character.
    let past = forge();
    assert_eq!(past.code, 70, "{past:?}");
    assert_eq!(
        past.line(),
        "mail-sourcing: akoed's answer cannot be read: akoed's answer runs past 67108864 bytes"
    );
    let closed = forge();
    assert_eq!(closed.code, 69, "{closed:?}");
    assert_eq!(
        closed.line(),
        "mail-sourcing: the connection to akoed failed: connection closed before akoed answered"
    );
}

#[test]
fn a_usage_error_exits_64_and_help_and_version_exit_0() {
    // §FS-interfaces.4.5; §FS-interfaces.1.1.1: akoe-forge takes one of its subcommands.
    let s = Session::new().started();
    for args in [&["--help"][..], &["--version"], &["send", "--help"]] {
        let ran = s.akoe(args);
        assert_eq!(ran.code, 0, "{args:?}: {ran:?}");
        assert!(!ran.out.is_empty(), "{args:?}: {ran:?}");
    }
    for args in [
        &["nonesuch"][..],
        &["wait", "--account", ACCOUNT],
        &["thread", "--account", ACCOUNT],
        &["resolve", ACCOUNT, "1", "maybe"],
        &["operation", "--account", ACCOUNT, "--key", "a", "1"],
    ] {
        let ran = s.akoe(args);
        assert_eq!(ran.code, 64, "{args:?}: {ran:?}");
        assert!(ran.out.is_empty(), "{args:?}: {ran:?}");
    }
    let request = ephor::messages(&s.block(), "").to_string();
    for args in [&["issues"][..], &[], &["messages", "reply"]] {
        let ran = Ran::of(s.d.forge(args, &request).unwrap());
        assert_eq!(ran.code, 64, "{args:?}: {ran:?}");
    }
}
