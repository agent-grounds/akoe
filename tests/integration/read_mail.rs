//! The read path on a synthetic mail account on the fake network: `messages`
//! vouches by a read that completes now, writes what it observed in one
//! transaction and answers from the store plus the bodies just read, never
//! writing a body; `thread` and `wait` read the same way
//! (§AR-overview.4.1, §AR-networks.4, §AR-rpc.2.1, §AR-forge.4, §AR-store.4).

use akoe_model::Reason;
use akoe_rpc::request::{MessagesRequest, ThreadRequest, WaitRequest};
use akoe_rpc::views::Cursor;
use akoe_rpc::{ClientError, ErrorCode};
use akoe_store::Store;
use akoe_testkit::Akoed;
use serde_json::json;

use crate::script::{mail, mailbox, send};

const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org"]
"#;

fn mail_me(replies: bool) -> String {
    format!(
        r#"network = "mail"
replies = {replies}

[mail]
address = "owner@example.org"
imap = {{ host = "imap.example.org" }}
smtp = {{ host = "smtp.example.org" }}

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#
    )
}

fn daemon(replies: bool) -> Akoed {
    let d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("mail-me", &mail_me(replies))])
        .unwrap();
    d.fake("mail-me").unwrap();
    d
}

fn messages() -> MessagesRequest {
    MessagesRequest {
        account: "mail-me".parse().unwrap(),
        scope: "all".parse().unwrap(),
    }
}

/// Bo's mail about crates and the owner's answer, one thread.
fn crates_thread() -> serde_json::Value {
    let mut answer = mail(
        "<a2@example.org>",
        "owner@example.org",
        "2026-12-01T09:00:00Z",
        "Ten crates, please.",
    );
    answer["recipients"] = json!({"to": ["bo@example.com"], "cc": [], "bcc": []});
    mailbox(
        &["<b1@example.com>", "<a2@example.org>"],
        vec![
            mail(
                "<b1@example.com>",
                "bo@example.com",
                "2026-12-01T08:00:00Z",
                "How many crates?",
            ),
            answer,
        ],
    )
}

#[test]
fn messages_answers_from_the_bodies_just_read_and_writes_none() {
    // §AR-overview.4.1 step 3, §AR-store.4: mail's words are never written down.
    let mut d = daemon(true);
    send(&d.fake("mail-me").unwrap(), crates_thread());
    d.start().unwrap();
    let answer = d.client().call(messages()).unwrap();
    assert_eq!(answer.units.len(), 1);
    let unit = &answer.units[0];
    assert_eq!(unit.id.to_string(), "k1");
    let words: Vec<&str> = unit.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(words, ["How many crates?", "Ten crates, please."]);
    let mine: Vec<bool> = unit.messages.iter().map(|m| m.mine).collect();
    assert_eq!(mine, [false, true]);
    assert_eq!(unit.room, None);
    assert!(unit.reasons.is_empty(), "a direct thread has no reason");
    assert_eq!(unit.updated_at.to_string(), "2026-12-01T09:00:00Z");
    let descriptor = unit.reply.as_ref().expect("a live thread carries one");
    assert_eq!(descriptor.generation.0, 2, "two messages advanced it");
    d.stop().unwrap();
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    let tx = store.read().unwrap();
    let conv = tx.conversations().unwrap().remove(0);
    let held = tx.messages_of(conv.key).unwrap();
    assert_eq!(held.len(), 2);
    assert!(held.iter().all(|m| m.words.is_none()), "no body is kept");
    assert!(!d.log().contains("crates"), "{}", d.log());
}

#[test]
fn a_read_that_does_not_finish_cannot_vouch_and_records_nothing() {
    // §AR-overview.4.1 step 2: a read that does not complete is never an answer.
    let mut d = daemon(true);
    let fake = d.fake("mail-me").unwrap();
    send(&fake, crates_thread());
    for _ in 0..2 {
        send(&fake, json!({"do": "read-fails", "what": "read of Sent"}));
    }
    d.start().unwrap();
    match d.client().call(messages()) {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::CannotVouch);
            assert_eq!(e.message, "read of Sent did not finish");
        }
        other => panic!("answered: {other:?}"),
    }
    let out = d.forge(&["messages"], &forge_request()).unwrap();
    assert!(!out.status.success(), "the source fails");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.starts_with("mail-me: "), "{err}");
    assert!(
        err.trim_end().ends_with("read of Sent did not finish"),
        "{err}"
    );
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    assert!(store.read().unwrap().conversations().unwrap().is_empty());
    drop(store);
    let answer = d.client().call(messages()).unwrap();
    assert_eq!(answer.units.len(), 1, "the next complete read answers");
}

fn forge_request() -> String {
    json!({"provider": "mail-me", "config": {"provider": "mail-me", "account": "mail-me", "scope": "all"}})
        .to_string()
}

#[test]
fn replies_off_puts_no_descriptor_on_messages_but_thread_keeps_one() {
    // §AR-rpc.2.1, §AR-forge.4: `replies` governs ephor's drafts, not --reply-to.
    let mut d = daemon(false);
    send(&d.fake("mail-me").unwrap(), crates_thread());
    d.start().unwrap();
    let answer = d.client().call(messages()).unwrap();
    assert!(answer.units[0].reply.is_none());
    let thread = d
        .client()
        .call(ThreadRequest {
            account: "mail-me".parse().unwrap(),
            conversation: "k1".parse().unwrap(),
        })
        .unwrap();
    assert_eq!(thread.units.len(), 1);
    assert!(thread.units[0].reply.is_some());
    assert_eq!(thread.units[0].messages.len(), 2);
    assert!(thread.merged.is_empty());
}

#[test]
fn two_threads_one_reply_shows_to_be_one_are_merged_and_both_rows_stay() {
    // §AR-overview.4.1 step 3 (merges), §AR-rpc.2.1: both ids stay, `thread` names the other.
    let mut d = daemon(true);
    let fake = d.fake("mail-me").unwrap();
    let one = |id: &str, from: &str, at: &str| mailbox(&[id], vec![mail(id, from, at, "Hello")]);
    send(
        &fake,
        one("<c1@example.com>", "cy@example.com", "2026-12-01T08:00:00Z"),
    );
    send(
        &fake,
        one("<c2@example.com>", "cy@example.com", "2026-12-01T08:05:00Z"),
    );
    d.start().unwrap();
    let first = d.client().call(messages()).unwrap();
    assert_eq!(first.units.len(), 2);
    let before = first.units[0].reply.unwrap().generation;
    let both = mail(
        "<c3@example.com>",
        "cy@example.com",
        "2026-12-01T10:00:00Z",
        "Same thing",
    );
    send(
        &fake,
        mailbox(
            &["<c1@example.com>", "<c2@example.com>", "<c3@example.com>"],
            vec![both],
        ),
    );
    let after = d.client().call(messages()).unwrap();
    assert_eq!(after.units.len(), 2, "both rows stay");
    for unit in &after.units {
        assert_eq!(unit.messages.len(), 3, "each row shows the whole thread");
        assert!(unit.reply.as_ref().unwrap().generation > before);
    }
    assert_eq!(after.units[0].reply, after.units[1].reply, "one descriptor");
    let thread = d
        .client()
        .call(ThreadRequest {
            account: "mail-me".parse().unwrap(),
            conversation: "k1".parse().unwrap(),
        })
        .unwrap();
    let merged: Vec<String> = thread.merged.iter().map(|m| m.id.to_string()).collect();
    assert_eq!(merged, ["k2"]);
}

#[test]
fn wait_answers_what_moved_after_the_cursor() {
    // §AR-rpc.2.5: the cursor is akoed's; an empty one cannot be compared.
    let mut d = daemon(true);
    let fake = d.fake("mail-me").unwrap();
    d.start().unwrap();
    let wait = |after: &Cursor| WaitRequest {
        account: "mail-me".parse().unwrap(),
        after: after.clone(),
    };
    let first = d.client().call(wait(&Cursor(String::new()))).unwrap();
    assert!(first.incomparable && !first.inbound);
    let quiet = d.client().call(wait(&first.cursor)).unwrap();
    assert!(!quiet.incomparable && !quiet.inbound, "{quiet:?}");
    assert_eq!(quiet.exit_code(), 75);
    send(&fake, crates_thread());
    let moved = d.client().call(wait(&quiet.cursor)).unwrap();
    assert!(moved.inbound, "Bo wrote after the cursor");
    assert_eq!(moved.conversations.len(), 1);
    assert_eq!(moved.conversations[0].to_string(), "k1");
    assert_ne!(moved.cursor, quiet.cursor);
    let again = d.client().call(wait(&moved.cursor)).unwrap();
    assert!(!again.inbound && again.conversations.is_empty());
    let ahead = d.client().call(wait(&Cursor("c:999999".into()))).unwrap();
    assert!(
        ahead.incomparable,
        "a cursor ahead of the sequence is not compared"
    );
    // A reason belongs to a room; a mail in no label room has none.
    let answer = d.client().call(messages()).unwrap();
    assert!(!answer.units[0].reasons.contains(&Reason::Mentioned));
}
