//! `akoe send --reply-to`: unlike a reply from ephor, whose descriptor is
//! checked before its lookup, a send's descriptor version and account are
//! checked only after the key's own lookup and the restored hold, so a key
//! the ledger holds is refused naming its operation, and a restored account
//! answers anything new `unknown`, naming the copy (§AR-ledger.2.1,
//! §AR-ledger.2 step 1 and step 2).

use akoe_rpc::request::SendRequest;
use akoe_rpc::{ClientError, ErrorCode};
use serde_json::{Value, json};

use super::{daemon, thread};

fn request(key: &str, reply_to: Value) -> SendRequest {
    SendRequest {
        account: "mail-me".parse().unwrap(),
        as_project: "crop-warden".parse().unwrap(),
        key: key.parse().unwrap(),
        to: vec![],
        cc: vec![],
        subject: None,
        label: None,
        body: "Ten crates.".into(),
        reply_to: Some(reply_to),
    }
}

/// The refusal a send gets: its message, or a panic naming what it got.
fn refused(d: &akoe_testkit::Akoed, r: SendRequest) -> String {
    match d.client().call(r) {
        Err(ClientError::Rpc(e)) if e.code == ErrorCode::Refused => e.message,
        other => panic!("the send should have been refused: {other:?}"),
    }
}

#[test]
fn a_reply_to_send_s_version_is_checked_after_its_key_s_lookup_and_the_hold() {
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    let mut v2 = t.target();
    v2["akoe"] = json!(2);
    // A new key: nothing holds it, so the version is what refuses it.
    let why = refused(&d, request("lead-3", v2.clone()));
    assert!(why.contains("akoe version 2"), "{why}");
    let sent = d.client().call(request("lead-1", t.target())).unwrap();
    assert_eq!(sent.operation.map(|n| n.0), Some(1));
    // The key's lookup comes first: it is operation 1, with another target.
    let why = refused(&d, request("lead-1", v2.clone()));
    assert!(
        why.contains("operation 1") && why.contains("a different reply target"),
        "{why}"
    );
    // Restored and not released: anything new is held, naming the copy.
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    assert!(d.akoe(&["backup", dir], None).unwrap().status.success());
    assert!(d.akoe(&["restore", dir], None).unwrap().status.success());
    let held = d.client().call(request("lead-2", v2)).unwrap();
    assert_eq!(held.exit_code(), 6, "{held:?}");
    let note = held.note.unwrap_or_default();
    assert!(note.contains("restored from a copy of"), "{note}");
    assert_eq!(fake.submissions().unwrap(), 1);
}
