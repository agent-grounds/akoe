//! `reply` through `akoe-forge`: admitted in one transaction with the lookup
//! first, attempted once, recorded, and answered with ephor's typed outcomes
//! and exit 0 (§AR-overview.4.2, §AR-ledger.2, §AR-ledger.3, §AR-forge.3,
//! §AR-forge.4).

use akoe_model::{Generation, ReplyDescriptor};
use akoe_rpc::request::ReplyRequest;
use akoe_rpc::{ClientError, ErrorCode};
use serde_json::json;

use super::{
    SUPPLIER, at, command, daemon, eventually, forge_reply, index_row, log_is_clean, observe,
    records, thread,
};
use crate::script::{mail, mailbox};

#[test]
fn a_reply_is_attempted_once_and_its_replay_answers_from_the_ledger() {
    // §AR-overview.4.2's example: the replay is answered without a session.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    let text = "Ten crates, please.";
    assert_eq!(
        forge_reply(&d, t.target(), text),
        (0, json!({"status": "accepted"}))
    );
    assert_eq!(
        forge_reply(&d, t.target(), text),
        (0, json!({"status": "accepted"}))
    );
    assert_eq!(fake.submissions().unwrap(), 1);
    d.stop().unwrap();
    log_is_clean(&d, &[text]);
}

#[test]
fn an_unknown_reply_is_held_and_blocks_a_different_one() {
    // §AR-forge.3: unknown names the operation; another reply is refused.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    command(
        &fake,
        json!({"do": "unknown", "why": "the session timed out"}),
    );
    let unknown = json!({"status": "unknown", "note":
        "mail-me: operation 1 may have reached the network; resolve it with akoe resolve"});
    assert_eq!(
        forge_reply(&d, t.target(), "Ten crates."),
        (0, unknown.clone())
    );
    assert_eq!(forge_reply(&d, t.target(), "Ten crates."), (0, unknown));
    assert_eq!(
        forge_reply(&d, t.target(), "Twelve crates."),
        (
            0,
            json!({"status": "refused", "note":
            "mail-me: blocked: operation 1 may have been accepted; nothing sent"})
        )
    );
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn a_rejected_reply_is_the_error_rejected_and_forge_prints_refused() {
    // §AR-rpc.2.5: rejected serves reply alone; §AR-forge.3 prints refused.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    command(
        &fake,
        json!({"do": "reject", "why": "550 mailbox unavailable"}),
    );
    let request = ReplyRequest {
        account: "mail-me".parse().unwrap(),
        target: t.target(),
        text: "Ten crates.".into(),
    };
    match d.client().call(request) {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::Rejected);
            assert_eq!(e.operation.map(|n| n.0), Some(1));
        }
        other => panic!("a rejected reply answered {other:?}"),
    }
    command(
        &fake,
        json!({"do": "reject", "why": "550 mailbox unavailable"}),
    );
    assert_eq!(
        forge_reply(&d, t.target(), "Ten crates."),
        (
            0,
            json!({"status": "refused", "note": "mail-me: operation 2 was rejected by the \
            network: 550 mailbox unavailable; nothing sent"})
        )
    );
    assert_eq!(fake.submissions().unwrap(), 2);
}

#[test]
fn a_stale_reply_names_the_newer_message_and_sends_nothing() {
    // §AR-ledger.2 step 5: a message after the descriptor's generation.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    let mut store = akoe_store::Store::open(&d.store_path("mail-me")).unwrap();
    observe(&mut store, t.key, "<o2@supplier.example.org>", 5, true);
    drop(store);
    d.start().unwrap();
    let (code, out) = forge_reply(&d, t.target(), "Ten crates.");
    assert_eq!((code, &out["status"]), (0, &json!("refused")), "{out}");
    let note = out["note"].as_str().unwrap();
    assert!(
        note.starts_with("mail-me: stale: newer message from orders@supplier.example.org at"),
        "{note}"
    );
    assert_eq!(fake.submissions().unwrap(), 0);
}

#[test]
fn a_reply_whose_headers_cannot_be_read_is_refused_with_nothing_admitted() {
    // §AR-networks.4: the fake's mailbox holds no copy, so the thread's one message is
    // gone and none is left whose headers a reply could read: HeadersUnread.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], false);
    d.start().unwrap();
    assert_eq!(
        forge_reply(&d, t.target(), "Ten crates."),
        (
            0,
            json!({"status": "refused", "note":
            "mail-me: cannot read the newest message's headers; nothing sent"})
        )
    );
    let request = ReplyRequest {
        account: "mail-me".parse().unwrap(),
        target: t.target(),
        text: "Ten crates.".into(),
    };
    match d.client().call(request) {
        Err(ClientError::Rpc(e)) => assert_eq!(e.code, ErrorCode::CannotVouch),
        other => panic!("{other:?}"),
    }
    assert_eq!(fake.submissions().unwrap(), 0);
    let (code, _) = super::akoe_operation(&d, &["1"]);
    assert_eq!(code, 5, "nothing was admitted");
}

#[test]
fn a_row_left_in_a_folder_no_longer_read_keeps_no_newest_message_from_being_gone() {
    // §AR-networks.4: the newest message's one row is in Suppliers, a folder the scope no
    // longer reads, so no copy speaks; the header search over the declared folders finds
    // none, and that row keeps it from no mark: the reply answers the message before it.
    let (mut d, fake) = daemon();
    let (o1, o2) = ("<o1@supplier.example.org>", "<o2@supplier.example.org>");
    let t = thread(&d, &[o1, o2], true);
    let mut store = akoe_store::Store::open(&d.store_path("mail-me")).unwrap();
    let tx = store.begin().unwrap();
    let mut row = index_row(o2, 2, at("2026-12-01T09:01:00Z"));
    tx.drop_mail_row(&row.location).unwrap();
    row.location.folder = "Suppliers".into();
    tx.put_mail_row(&row).unwrap();
    tx.commit().unwrap();
    drop(store);
    d.start().unwrap();
    assert_eq!(
        forge_reply(&d, t.target(), "Ten crates."),
        (0, json!({"status": "accepted"}))
    );
    assert_eq!(fake.submissions().unwrap(), 1);
    assert_eq!(records(&fake, "headers").len(), 1, "one search, then gone");
}

#[test]
fn a_header_read_that_does_not_finish_looks_up_again_and_joins_what_was_admitted_meanwhile() {
    // §AR-networks.4: before it refuses, admission runs again, the lookup first, so a reply
    // identical to one admitted during its header read joins that one (§AR-ledger.2 step 1).
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], false);
    let o1 = mail(
        "<o1@supplier.example.org>",
        SUPPLIER,
        "2026-12-01T09:00:00Z",
        "Crates?",
    );
    command(&fake, mailbox(&["<o1@supplier.example.org>"], vec![o1]));
    d.start().unwrap();
    for c in ["hang-headers", "hang-headers", "hang"] {
        command(&fake, json!({ "do": c }));
    }
    let text = "Ten crates, please.";
    let reply = || {
        let (d, target) = (&d, t.target());
        move || forge_reply(d, target, text)
    };
    std::thread::scope(|s| {
        let first = s.spawn(reply());
        eventually("the first header read", || {
            records(&fake, "headers").len() == 1
        });
        let second = s.spawn(reply());
        eventually("the second's admission", || {
            d.log().matches("needs-headers").count() == 2
        });
        command(&fake, json!({"do": "release-headers", "finished": true}));
        eventually("the first's submission", || {
            fake.submissions().unwrap() == 1
        });
        command(&fake, json!({"do": "release-headers", "finished": false}));
        command(&fake, json!({"do": "release", "outcome": "accepted"}));
        let accepted = (0, json!({"status": "accepted"}));
        assert_eq!(first.join().unwrap(), accepted);
        assert_eq!(
            second.join().unwrap(),
            accepted,
            "never told nothing was sent"
        );
    });
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn a_reply_identical_to_one_still_reading_headers_is_never_told_nothing_was_sent() {
    // §AR-networks.4: the second waits for the first's header read rather than read and
    // be refused beside it; the first's read does not finish, and with the second still
    // to read it is told to ask again, never nothing sent, as the second is then sent.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], false);
    let o1 = mail(
        "<o1@supplier.example.org>",
        SUPPLIER,
        "2026-12-01T09:00:00Z",
        "Crates?",
    );
    command(&fake, mailbox(&["<o1@supplier.example.org>"], vec![o1]));
    d.start().unwrap();
    for c in ["hang-headers", "hang-headers", "hang"] {
        command(&fake, json!({ "do": c }));
    }
    let text = "Ten crates, please.";
    let reply = || {
        let (d, target) = (&d, t.target());
        move || forge_reply(d, target, text)
    };
    std::thread::scope(|s| {
        let first = s.spawn(reply());
        eventually("the first header read", || {
            records(&fake, "headers").len() == 1
        });
        let second = s.spawn(reply());
        eventually("the second's admission", || {
            d.log().matches("needs-headers").count() == 2
        });
        command(&fake, json!({"do": "release-headers", "finished": false}));
        let (code, out) = first.join().unwrap();
        command(&fake, json!({"do": "release-headers", "finished": true}));
        eventually("the submission", || fake.submissions().unwrap() == 1);
        command(&fake, json!({"do": "release", "outcome": "accepted"}));
        assert_eq!(second.join().unwrap(), (0, json!({"status": "accepted"})));
        assert_ne!(
            out["status"],
            json!("refused"),
            "told nothing was sent: {out}"
        );
        assert_ne!(code, 0, "ephor keeps the send pending: {out}");
    });
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn a_descriptor_of_another_version_or_no_conversation_is_refused() {
    // §AR-forge.4 and §AR-ledger.2 step 2; a malformed target is no answer.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    let mut v2 = t.target();
    v2["akoe"] = json!(2);
    assert_eq!(
        forge_reply(&d, v2, "Ten crates."),
        (
            0,
            json!({"status": "refused", "note": "mail-me: the reply target is of akoe \
            version 2, which this akoe does not know; nothing sent"})
        )
    );
    let elsewhere = ReplyDescriptor::new(
        t.descriptor.account,
        akoe_model::ConversationKey(99),
        Generation(1),
    );
    let (code, out) = forge_reply(&d, elsewhere.to_value(), "Ten crates.");
    assert_eq!((code, &out["status"]), (0, &json!("refused")), "{out}");
    assert!(
        out["note"]
            .as_str()
            .unwrap()
            .contains("no such conversation"),
        "{out}"
    );
    let (code, _) = forge_reply(&d, json!({"akoe": 1, "conversation": 1}), "Ten crates.");
    assert_eq!(code, 70, "a malformed target is a malformed request");
    assert_eq!(fake.submissions().unwrap(), 0);
}

#[test]
fn a_fake_mail_account_with_no_smtp_server_cannot_send() {
    // §AR-ledger.2.1 (Allowed): with no SMTP server, the fake cannot send, as mail cannot.
    let (mut d, fake) =
        super::daemon_with(&super::MAIL_ME.replace("smtp = { host = \"smtp.example.org\" }\n", ""));
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    assert_eq!(
        forge_reply(&d, t.target(), "Ten crates."),
        (
            0,
            json!({"status": "refused", "note": "mail-me: this account cannot send; nothing sent"})
        )
    );
    let (code, _) = super::akoe_send(&d, "lead-1", "bo@example.com", "Two sacks.");
    assert_eq!(code, 2);
    assert_eq!(fake.submissions().unwrap(), 0);
}
