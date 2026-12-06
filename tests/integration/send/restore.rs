//! The send path across `akoe backup`, `akoe restore` and `akoe
//! release-restore`: a restored account answers a replay of what its copy
//! holds from the ledger, holds anything new, `unknown` naming the copy, and
//! is listed for a person until one releases it (§AR-ledger.2 step 2,
//! §AR-store.5, §AR-rpc.2.4).

use akoe_rpc::answer_read::AttentionWhat;
use akoe_rpc::request::AttentionRequest;
use akoe_testkit::Akoed;
use serde_json::json;

use super::{akoe_send, daemon, forge_reply, thread};

/// Whether `attention` lists a restore of `mail-me`.
fn restore_listed(d: &Akoed) -> bool {
    let answer = d.client().call(AttentionRequest {}).unwrap();
    answer
        .items
        .iter()
        .any(|i| matches!(i.what, AttentionWhat::Restored { .. }))
}

/// `akoe <command> <arg>` as a person runs it: the exit code.
fn person(d: &Akoed, command: &str, arg: &str) -> i32 {
    let out = d.akoe(&[command, arg], None).unwrap();
    out.status.code().unwrap_or(-1)
}

#[test]
fn a_restored_account_holds_what_is_new_until_a_person_releases_it() {
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    let (code, sent) = akoe_send(&d, "lead-1", "ana@example.com", "One sack.");
    assert_eq!((code, &sent["operation"]), (0, &json!(1)), "{sent}");
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    assert_eq!(person(&d, "backup", dir), 0);
    // Admitted after the copy, so the restored ledger lacks it.
    let accepted = (0, json!({"status": "accepted"}));
    assert_eq!(forge_reply(&d, t.target(), "Ten crates."), accepted);
    assert_eq!(person(&d, "restore", dir), 0);
    assert!(restore_listed(&d));
    // The lookup still comes first: the copy holds operation 1.
    let (code, replay) = akoe_send(&d, "lead-1", "ana@example.com", "One sack.");
    assert_eq!((code, &replay["operation"]), (0, &json!(1)), "{replay}");
    // Anything new is held: unknown, exit 0 through akoe-forge, naming the copy.
    let (code, held) = forge_reply(&d, t.target(), "Ten crates.");
    assert_eq!((code, &held["status"]), (0, &json!("unknown")), "{held}");
    let note = held["note"].as_str().unwrap();
    assert!(note.contains("restored from a copy of"), "{note}");
    assert!(note.contains("akoe release-restore mail-me"), "{note}");
    let (code, out) = akoe_send(&d, "lead-2", "bo@example.com", "Two sacks.");
    assert_eq!((code, &out["operation"]), (6, &json!(null)), "{out}");
    assert_eq!(fake.submissions().unwrap(), 2, "nothing new went out");
    // The person checked what went out since the copy and releases it.
    assert_eq!(person(&d, "release-restore", "mail-me"), 0);
    assert!(!restore_listed(&d));
    let (code, out) = akoe_send(&d, "lead-2", "bo@example.com", "Two sacks.");
    assert_eq!((code, &out["outcome"]), (0, &json!("accepted")), "{out}");
    assert_eq!(fake.submissions().unwrap(), 3);
}
