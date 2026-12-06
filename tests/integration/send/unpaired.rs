//! `reply` and `send` on an account that starts with no adapter, as a mail
//! account whose secret is missing does (§AR-overview.5.1): the lookup reads
//! only the ledger, so what Akoe already admitted is answered as recorded,
//! a restored account still holds anything new, and anything else new is
//! refused at the Allowed step, "this account cannot send", never `internal`
//! (§AR-ledger.2 step 1, step 2 and step 7, §AR-rpc.3.1).

use akoe_model::ReplyDescriptor;
use akoe_store::Store;
use serde_json::json;

use super::{akoe_send, daemon, forge_reply, thread};

#[test]
fn an_account_with_no_adapter_answers_from_its_ledger_and_cannot_send() {
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    let text = "Thanks, confirmed.";
    let accepted = (0, json!({"status": "accepted"}));
    assert_eq!(forge_reply(&d, t.target(), text), accepted);
    let (code, sent) = akoe_send(&d, "lead-1", "ana@example.com", "One sack.");
    assert_eq!((code, &sent["operation"]), (0, &json!(2)), "{sent}");
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    let out = d.akoe(&["backup", dir], None).unwrap();
    assert!(out.status.success(), "{out:?}");
    d.stop().unwrap();
    assert_eq!(fake.submissions().unwrap(), 2);

    // The fake goes and no secret was ever written: the account has no adapter.
    std::fs::remove_dir_all(fake.dir()).unwrap();
    assert!(!d.secrets_dir("mail-me").join("secret").exists());
    let now = {
        let mut store = Store::open(&d.store_path("mail-me")).unwrap();
        let tx = store.read().unwrap();
        tx.generation(t.key).unwrap()
    };
    let fresh = ReplyDescriptor::new(t.descriptor.account, t.key, now).to_value();
    d.start().unwrap();

    // Step 1: each replay is found and answered as recorded; nothing is sent.
    assert_eq!(forge_reply(&d, t.target(), text), accepted);
    let (code, replay) = akoe_send(&d, "lead-1", "ana@example.com", "One sack.");
    assert_eq!(
        (code, &replay["operation"], &replay["outcome"]),
        (0, &json!(2), &json!("accepted")),
        "{replay}"
    );
    // Step 7: anything new is the typed refusal, not a defect.
    let cannot = (
        0,
        json!({"status": "refused", "note": "mail-me: this account cannot send; nothing sent"}),
    );
    assert_eq!(forge_reply(&d, fresh.clone(), "Twelve crates."), cannot);
    let (code, out) = akoe_send(&d, "lead-2", "bo@example.com", "Two sacks.");
    assert_eq!(code, 2, "{out}");

    // Step 2: restored from the copy, still with no adapter, anything new is
    // held, naming the copy, while a replay is still answered.
    let out = d.akoe(&["restore", dir], None).unwrap();
    assert!(out.status.success(), "{out:?}");
    let (code, held) = forge_reply(&d, fresh, "Twelve crates.");
    assert_eq!((code, &held["status"]), (0, &json!("unknown")), "{held}");
    let note = held["note"].as_str().unwrap();
    assert!(note.contains("restored from a copy of"), "{note}");
    assert_eq!(forge_reply(&d, t.target(), text), accepted);
    assert!(!d.log().contains("internal"), "{}", d.log());
}
