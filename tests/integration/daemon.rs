//! The built `akoed`, run by the test kit's harness in a temporary home: it
//! starts and answers `status`, refuses a method on the wrong socket, answers
//! a request it cannot read, and recovers an operation left `attempting` as
//! `unknown` across a restart (§AR-overview.5, §AR-rpc.1, §AR-rpc.3.3,
//! §AR-ledger.4, §AR-testing.4.1, §AR-testing.5).
//!
//! The account is a synthetic mail account on the fake network; every
//! address is under example.org (§FS-privacy.3).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use akoe_model::payload::Payload;
use akoe_model::{Generation, OperationKind, OperationNumber, OperationState, Timestamp};
use akoe_rpc::frame::MAX_LINE_BYTES;
use akoe_rpc::request::{ResolveRequest, StatusRequest};
use akoe_rpc::{ClientError, ErrorCode, Socket};
use akoe_store::{ConversationVenue, NewConversation, NewOperation, Store};
use akoe_testkit::{Akoed, HarnessError};

const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org"]
"#;

const MAIL_ME: &str = r#"network = "mail"

[mail]
address = "owner@example.org"
imap = { host = "imap.example.org" }
smtp = { host = "smtp.example.org" }

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#;

/// A daemon configured with `mail-me` on the fake network, not yet started.
fn daemon() -> Akoed {
    let d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("mail-me", MAIL_ME)]).unwrap();
    d.fake("mail-me").unwrap();
    d
}

fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}

/// Leaves a reply to Bo marked `attempting` in `mail-me`'s store, as a daemon
/// killed between the mark and the outcome leaves it (§AR-ledger.3).
fn leave_attempting(d: &Akoed) -> OperationNumber {
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    let tx = store.begin().unwrap();
    let thread = tx
        .create_conversation(&NewConversation {
            venue: ConversationVenue::MailThread,
            room: None,
            parent_unknown: false,
            first_seen: at("2026-12-01T08:00:00Z"),
        })
        .unwrap();
    let n = tx
        .admit(&NewOperation {
            kind: OperationKind::Reply,
            conversation: thread.key,
            generation: Some(Generation(0)),
            caller_key: None,
            unit: thread.unit,
            payload: Payload::Reply {
                text: "Ten crates, please.".into(),
            },
            uid: 1000,
            project: None,
            at: at("2026-12-01T09:00:00Z"),
        })
        .unwrap();
    tx.freeze(n, b"To: bo@example.com\r\n\r\nTen crates, please.", None)
        .unwrap();
    tx.mark_attempting(n, at("2026-12-01T09:00:01Z")).unwrap();
    tx.commit().unwrap();
    n
}

#[test]
fn akoed_starts_and_answers_status_on_the_read_socket() {
    // §AR-overview.5: the sockets open last, and then every account answers.
    let mut d = daemon();
    d.start().unwrap();
    let status = d.client().call(StatusRequest {}).unwrap();
    assert_eq!(status.accounts.len(), 1);
    let mail = &status.accounts[0];
    assert_eq!(mail.account.as_str(), "mail-me");
    assert!(mail.unknown_operations.is_empty());
    assert!(mail.record_bytes > 0);
    let out = d.akoe(&["status"], None).unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("mail-me"));
    d.stop().unwrap();
    // §AR-overview.6: the log names the account and counts, never an address.
    let log = d.log();
    assert!(log.contains("ready accounts=1"), "{log}");
    assert!(!log.contains("example.org"), "{log}");
}

#[test]
fn a_method_on_the_wrong_socket_is_refused_by_the_socket() {
    // §AR-rpc.1: the socket, not the method's name, grants.
    let mut d = daemon();
    d.start().unwrap();
    let client = d.client();
    for socket in [Socket::Send, Socket::Admin] {
        match client.call_on(socket, StatusRequest {}) {
            Err(ClientError::Rpc(e)) => assert_eq!(e.code, ErrorCode::WrongSocket),
            other => panic!("status on {socket:?}: {other:?}"),
        }
    }
    let resolve = ResolveRequest {
        account: "mail-me".parse().unwrap(),
        operation: OperationNumber(1),
        finding: akoe_model::Finding::Sent,
    };
    match client.call_on(Socket::Read, resolve) {
        Err(ClientError::Rpc(e)) => assert_eq!(e.code, ErrorCode::WrongSocket),
        other => panic!("resolve on read.sock: {other:?}"),
    }
    let status = client.call(StatusRequest {});
    assert!(status.is_ok(), "the right socket still answers");
}

/// Writes `request` raw to `read.sock` and reads the one line `akoed` answers.
fn raw(d: &Akoed, request: &[u8]) -> serde_json::Value {
    let path = d.socket_dir().path(Socket::Read);
    let mut stream = UnixStream::connect(path).unwrap();
    stream.write_all(request).unwrap();
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).unwrap();
    serde_json::from_str(&answer).unwrap_or_else(|e| panic!("{e}: {answer:?}"))
}

#[test]
fn a_request_that_is_not_utf8_or_runs_past_the_frame_is_answered_internal() {
    // §AR-rpc.3.3: read as bytes under the frame's limit; never dropped unanswered.
    let mut d = daemon();
    d.start().unwrap();
    let latin = raw(&d, b"{\"v\":1,\"method\":\"status\",\"x\":\"\xff\xfe\"}\n");
    assert_eq!(latin["error"]["code"], "internal", "{latin}");
    let words = latin["error"]["message"].as_str().unwrap();
    assert!(words.starts_with("the request is not UTF-8: "), "{latin}");
    let mut long = b"{\"v\":1,\"method\":\"status\",\"xx\":\"".to_vec();
    while (long.len() as u64) < MAX_LINE_BYTES {
        long.extend_from_slice("\u{0436}".as_bytes());
    }
    long.truncate(MAX_LINE_BYTES as usize);
    let inside = std::str::from_utf8(&long).is_err();
    assert!(inside, "the limit cuts inside a character");
    let cut = raw(&d, &long);
    assert_eq!(cut["error"]["code"], "internal", "{cut}");
    assert_eq!(
        cut["error"]["message"], "the request runs past 67108864 bytes",
        "{cut}"
    );
    assert!(
        d.client().call(StatusRequest {}).is_ok(),
        "akoed still answers"
    );
    d.stop().unwrap();
    let log = d.log();
    assert_eq!(
        log.matches("request outcome=unreadable").count(),
        2,
        "{log}"
    );
}

#[test]
fn an_attempting_operation_is_unknown_after_a_restart_and_nothing_is_resubmitted() {
    // §AR-ledger.4: recovery settles what was in flight before the sockets open.
    let mut d = daemon();
    let n = leave_attempting(&d);
    d.start().unwrap();
    let status = d.client().call(StatusRequest {}).unwrap();
    assert_eq!(status.accounts[0].unknown_operations, vec![n]);
    assert!(
        d.log().contains(&format!(
            "recovered account=mail-me op={} outcome=unknown",
            n.0
        )),
        "{}",
        d.log()
    );
    // Killed and started again, the operation stays unknown and is not attempted.
    d.kill().unwrap();
    d.start().unwrap();
    let status = d.client().call(StatusRequest {}).unwrap();
    assert_eq!(status.accounts[0].unknown_operations, vec![n]);
    d.stop().unwrap();
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    let op = store.read().unwrap().operation(n).unwrap().unwrap();
    assert_eq!(op.state, OperationState::Unknown);
    assert_eq!(
        op.diagnosis.as_deref(),
        Some("Akoe stopped during the attempt")
    );
    assert_eq!(d.fake("mail-me").unwrap().submissions().unwrap(), 0);
}

#[test]
fn a_kill_point_that_names_no_point_stops_the_start() {
    // §AR-testing.5: AKOE_KILL_AT names one of six points; a typo is not passed over.
    let mut d = daemon();
    match d.start_with(&[("AKOE_KILL_AT", "after-lunch")]) {
        Err(HarnessError::Exited { status, log }) => {
            assert_eq!(status.code(), Some(64));
            assert!(log.contains("after-lunch"), "{log}");
        }
        other => panic!("started: {other:?}"),
    }
    d.start_with(&[("AKOE_KILL_AT", "after-mark")]).unwrap();
    assert!(d.wait_exit(Duration::from_millis(50)).unwrap().is_none());
}
