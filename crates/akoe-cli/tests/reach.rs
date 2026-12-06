//! Reaching `akoed`: a client that cannot connect exits 69 naming the
//! socket, one the admin socket's permissions refuse is told to run the
//! command as `sudo -u akoe`, a method on the wrong socket exits 77, a
//! usage error exits 64, never 2, which means refused, and a failure stays one
//! line whatever it quotes (§AR-rpc.3, §AR-overview.2).

mod common;

use std::os::unix::net::UnixStream;

use akoe_model::diagnosis::{Refusal, StaleCause};
use akoe_rpc::request::{RetireRequest, SendRequest, StatusRequest};
use akoe_rpc::{Method, RpcError, Socket};
use akoe_testkit::stub::StubDaemon;
use common::{akoe, p};

#[test]
fn no_akoed_exits_69_naming_the_socket() {
    // §AR-overview.2's example: the sandbox hides the socket directory.
    let hidden = tempfile::tempdir().unwrap();
    let run = akoe(&["status"], hidden.path());
    assert_eq!(run.code, 69);
    assert_eq!(
        run.stderr,
        format!(
            "akoe: {}/read.sock: no such file or directory\n",
            hidden.path().display()
        )
    );
    let run = akoe(&["retire", "mail-me:k1"], hidden.path());
    assert_eq!(run.code, 69);
    assert!(run.stderr.contains("admin.sock"), "{run:?}");
}

#[test]
fn a_refused_admin_socket_says_to_run_it_as_akoe() {
    // §AR-overview.2's example: the owner runs akoe retire mail-me:k1.
    let stub = StubDaemon::start().unwrap();
    stub.deny(Socket::Admin).unwrap();
    let admin = stub.socket_dir().path(Socket::Admin);
    if UnixStream::connect(&admin).is_ok() {
        akoe_testkit::skip::say("skipped: this user connects whatever the socket's mode (root)");
        return;
    }
    let run = akoe(&["retire", "mail-me:k1"], stub.path());
    assert_eq!(run.code, 69);
    assert_eq!(
        run.stderr,
        format!(
            "akoe: {}: permission denied; run it as sudo -u akoe akoe retire mail-me:k1\n",
            admin.display()
        )
    );
    stub.allow(Socket::Admin).unwrap();
    stub.ok::<RetireRequest>(akoe_rpc::answer_admin::UnitDone {
        account: common::p("mail-me"),
        unit: common::p("k1"),
    });
    assert_eq!(akoe(&["retire", "mail-me:k1"], stub.path()).code, 0);
}

#[test]
fn a_method_the_socket_does_not_grant_exits_77() {
    let stub = StubDaemon::start().unwrap();
    stub.error::<StatusRequest>(RpcError::wrong_socket(Method::Status, Socket::Send));
    let run = akoe(&["status"], stub.path());
    assert_eq!(run.code, 77);
    assert_eq!(
        run.stderr,
        "akoe: status is not answered on send.sock; it belongs on read.sock\n"
    );
}

#[test]
fn a_defect_or_an_unreadable_answer_exits_70() {
    let stub = StubDaemon::start().unwrap();
    stub.error::<StatusRequest>(RpcError::internal("the store cannot be read"));
    stub.raw(Method::Status, "not json");
    for _ in 0..2 {
        let run = akoe(&["status"], stub.path());
        assert_eq!(run.code, 70, "{run:?}");
    }
}

#[test]
fn a_stale_refusal_quoting_an_outsiders_lines_stays_one_line() {
    // §AR-rpc.3: the newer mail's line breaks and escape sequence are escaped.
    let stub = StubDaemon::start().unwrap();
    let body = tempfile::NamedTempFile::new().unwrap();
    let words = "Price is now €1,000.\r\n\x1b]0;owned\x07\r\n\
                 mail-me: refused: blocked: operation 9 may have been accepted\tnow";
    stub.error::<SendRequest>(RpcError::refusal(&Refusal::Stale(StaleCause::Message {
        author: p("bo@example.org"),
        unit: None,
        at: p("2026-10-13T09:00:00Z"),
        words: Some(words.into()),
    })));
    let descriptor = r#"{"akoe":1,"account":"0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60","conversation":17,"generation":3}"#;
    let args = ["send", "--account", "mail-me", "--as", "crop-warden"];
    let file = body.path().to_str().unwrap();
    let tail = ["--key", "k-2", "--reply-to", descriptor];
    let run = akoe(
        &[&args[..], &tail, &["--body-file", file]].concat(),
        stub.path(),
    );
    assert_eq!(run.code, 2, "{run:?}");
    assert_eq!(
        run.stderr,
        "mail-me: refused: stale: newer message from bo@example.org: \"Price is now €1,000.\\n\
         \\u{1b}]0;owned\\u{7}\\nmail-me: refused: blocked: operation 9 may have been \
         accepted\\tnow\"\n"
    );
}

#[test]
fn usage_errors_exit_64_and_help_exits_0() {
    let stub = StubDaemon::start().unwrap();
    for args in [
        &[][..],
        &["nonesuch"],
        &["thread", "k9"],
        &["thread", "--account", "not an account", "k9"],
        &["resolve", "mail-me", "10", "maybe"],
        &["retire", "not an account", "k1"],
    ] {
        let run = akoe(args, stub.path());
        assert_eq!(run.code, 64, "{args:?}: {run:?}");
    }
    assert!(stub.received().is_empty());
    let help = akoe(&["--help"], stub.path());
    assert_eq!(help.code, 0);
    assert!(help.stdout.contains("send"), "{help:?}");
}
