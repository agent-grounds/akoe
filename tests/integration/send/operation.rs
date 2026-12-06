//! `akoe operation`: the recorded outcome by number or by key, with its
//! `--as`, exiting 0, 3 or 6 by the outcome; a restored account no person has
//! released answers 6, naming the copy, for what the copy lacks
//! (§AR-ledger.1, §AR-ledger.2 step 2, §AR-store.5).

use akoe_store::Store;
use serde_json::json;

use super::{akoe_operation, akoe_send, at, command, daemon};

#[test]
fn operation_shows_the_newest_with_a_key_and_exits_by_its_outcome() {
    let (mut d, fake) = daemon();
    d.start().unwrap();
    command(&fake, json!({"do": "reject", "why": "554 relay refused"}));
    let (code, out) = akoe_send(&d, "lead-3", "cy@example.com", "One sack.");
    assert_eq!((code, &out["outcome"]), (3, &json!("rejected")), "{out}");
    assert_eq!(out["note"], "554 relay refused");
    let (code, view) = akoe_operation(&d, &["1"]);
    assert_eq!(
        (code, &view["outcome"], &view["as"]),
        (3, &json!("rejected"), &json!("crop-warden"))
    );
    assert_eq!(view["note"], "554 relay refused");
    // A definite failure is tried again under its key as a new operation.
    let (code, out) = akoe_send(&d, "lead-3", "cy@example.com", "One sack.");
    assert_eq!((code, &out["operation"]), (0, &json!(2)), "{out}");
    let (code, view) = akoe_operation(&d, &["--key", "lead-3"]);
    assert_eq!(
        (code, &view["number"], &view["state"]),
        (0, &json!(2), &json!("accepted"))
    );
    assert!(
        view["native_id"].as_str().unwrap().starts_with("<fake.2."),
        "{view}"
    );
    command(&fake, json!({"do": "unknown", "why": "reset after DATA"}));
    let (code, out) = akoe_send(&d, "lead-4", "cy@example.com", "Two sacks.");
    assert_eq!((code, &out["outcome"]), (6, &json!("unknown")), "{out}");
    assert_eq!(akoe_operation(&d, &["3"]).0, 6);
    let (code, _) = akoe_operation(&d, &["41"]);
    assert_eq!(
        code, 5,
        "no such operation, and no restore holds the account"
    );
}

#[test]
fn a_restored_unreleased_account_answers_what_the_copy_lacks_as_held() {
    // §AR-ledger.2 step 2: what the copy lacks is held, exit 6, never 5.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    let (code, _) = akoe_send(&d, "lead-5", "ana@example.com", "Four sacks.");
    assert_eq!(code, 0);
    d.stop().unwrap();
    let path = d.store_path("mail-me");
    let copy = d.home().join("copy.sqlite");
    Store::open(&path)
        .unwrap()
        .backup_to(&copy, at("2026-12-01T10:00:00Z"))
        .unwrap();
    drop(Store::restore(&copy, &path, at("2026-12-02T08:00:00Z")).unwrap());
    d.start().unwrap();
    assert_eq!(
        akoe_operation(&d, &["1"]).0,
        0,
        "the copy holds operation 1"
    );
    let (code, held) = akoe_operation(&d, &["--key", "lead-6"]);
    assert_eq!(code, 6, "{held}");
    assert_eq!(
        (&held["operation"], &held["outcome"], &held["copy"]),
        (&json!(null), &json!("unknown"), &json!("2026-12-01"))
    );
    assert!(
        held["note"]
            .as_str()
            .unwrap()
            .contains("restored from a copy of 2026-12-01")
    );
    // A new send under the hold is unknown, with nothing admitted.
    let (code, out) = akoe_send(&d, "lead-6", "ana@example.com", "Five sacks.");
    assert_eq!(
        (code, &out["operation"], &out["conversation"]),
        (6, &json!(null), &json!(null))
    );
    assert_eq!(fake.submissions().unwrap(), 1);
}
