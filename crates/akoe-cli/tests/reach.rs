//! Reaching `akoed`: a client that cannot connect exits 69 naming the
//! socket, one the admin socket's permissions refuse is told to run the
//! command as `sudo -u akoe`, a method on the wrong socket exits 77, and a
//! usage error exits 64, never 2, which means refused (§AR-rpc.3,
//! §AR-overview.2).

mod common;

use std::os::unix::net::UnixStream;

use akoe_rpc::request::{RetireRequest, StatusRequest};
use akoe_rpc::{Method, RpcError, Socket};
use akoe_testkit::stub::StubDaemon;
use common::akoe;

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
