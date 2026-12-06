//! The read path on a synthetic mail account on the fake network: `messages`
//! vouches by a read that completes now, writes what it observed in one
//! transaction and answers from the store plus the bodies just read, never
//! writing a body; `thread` and `wait` read the same way
//! (§AR-overview.4.1, §AR-networks.4, §AR-rpc.2.1, §AR-forge.4, §AR-store.4).

use akoe_model::Reason;
use akoe_rpc::answer_read::AttentionWhat;
use akoe_rpc::request::{
    AttentionRequest, ConfigShowRequest, MessagesRequest, ReloadRequest, StatusRequest,
    ThreadRequest, WaitRequest,
};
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
pub(crate) fn crates_thread() -> serde_json::Value {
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

/// The record's size, as `status` states it.
fn record_bytes(d: &Akoed) -> u64 {
    d.client().call(StatusRequest {}).unwrap().accounts[0].record_bytes
}

/// Writes `mail-me` with `quota`, or none, and reloads it.
fn requota(d: &Akoed, quota: Option<u64>) {
    let line = quota.map(|q| format!("quota = {q}\n")).unwrap_or_default();
    let file = mail_me(true).replacen("\n\n[mail]", &format!("\n{line}\n[mail]"), 1);
    d.write_config(MAIN, &[("mail-me", &file)]).unwrap();
    d.client().call(ReloadRequest {}).unwrap();
}

#[test]
fn a_read_that_would_pass_the_quota_records_nothing_and_the_source_fails() {
    // §AR-store.5.1: a commit that would take the record past the quota is rolled
    // back and names it; the read below the quota passes `vouch`'s check first.
    let mut d = daemon(true);
    let fake = d.fake("mail-me").unwrap();
    send(&fake, crates_thread());
    d.start().unwrap();
    assert_eq!(d.client().call(messages()).unwrap().units.len(), 1);
    let before = record_bytes(&d);
    let quota = before + 1;
    requota(&d, Some(quota));
    for n in 0..100 {
        let id = format!("<c{n}@example.com>");
        let words = format!("Crate order {n}, as discussed last week at the market.");
        let at = "2026-12-02T08:00:00Z";
        send(
            &fake,
            mailbox(&[&id], vec![mail(&id, "cy@example.com", at, &words)]),
        );
    }
    let full = format!("record quota {quota} bytes reached");
    match d.client().call(messages()) {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::CannotVouch);
            assert_eq!(e.message, full);
        }
        other => panic!("answered: {other:?}"),
    }
    let out = d.forge(&["messages"], &forge_request()).unwrap();
    assert!(!out.status.success(), "the source fails");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err.trim_end(), format!("mail-me: cannot vouch: {full}"));
    assert_eq!(record_bytes(&d), before, "nothing was recorded");
    // Raised, the next read records the mail, and the refused reads issued no id.
    requota(&d, None);
    let answer = d.client().call(messages()).unwrap();
    let mut ids: Vec<String> = answer.units.iter().map(|u| u.id.to_string()).collect();
    ids.sort();
    let mut issued: Vec<String> = (1..=101).map(|n| format!("k{n}")).collect();
    issued.sort();
    assert_eq!(ids, issued);
    assert!(record_bytes(&d) > before);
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

/// Leaves a reply to Bo marked `attempting` on a thread of its own, as a
/// daemon killed between the mark and the outcome leaves it (§AR-ledger.3).
fn leave_attempting(d: &Akoed) {
    use akoe_model::payload::Payload;
    use akoe_model::{Generation, OperationKind};
    use akoe_store::{ConversationVenue, NewConversation, NewOperation};
    let at = |s: &str| s.parse().unwrap();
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
    tx.mark_attempting(n, at("2026-12-01T09:00:01Z")).unwrap();
    tx.commit().unwrap();
}

#[test]
fn attention_lists_an_unknown_reply_with_its_row_and_never_a_merge() {
    // §AR-rpc.2.4: every unknown operation asks; a merge is never an item.
    let mut d = daemon(true);
    leave_attempting(&d);
    let fake = d.fake("mail-me").unwrap();
    let one = |id: &str| {
        mailbox(
            &[id],
            vec![mail(id, "cy@example.com", "2026-12-01T08:00:00Z", "Hi")],
        )
    };
    send(&fake, one("<c1@example.com>"));
    send(&fake, one("<c2@example.com>"));
    send(
        &fake,
        mailbox(&["<c1@example.com>", "<c2@example.com>"], vec![]),
    );
    d.start().unwrap();
    d.client().call(messages()).unwrap();
    let attention = d.client().call(AttentionRequest {}).unwrap();
    assert_eq!(attention.items.len(), 1, "{attention:?}");
    let item = &attention.items[0];
    assert!(item.asks && attention.needs_response());
    assert_eq!(
        item.resolve,
        "sudo -u akoe akoe resolve mail-me 1 sent|not-sent"
    );
    match &item.what {
        AttentionWhat::Operation { operation, row, .. } => {
            assert_eq!(operation.0, 1);
            assert_eq!(row.as_deref(), Some("mail-me:k1"));
        }
        other => panic!("{other:?}"),
    }
    let shown = d.client().call(ConfigShowRequest {}).unwrap();
    let cannot = &shown.accounts[0].cannot_report;
    assert!(
        cannot.iter().any(|l| l.starts_with("edits: none")),
        "{cannot:?}"
    );
    assert!(
        cannot
            .iter()
            .any(|l| l.starts_with("deletions: not reported")),
        "{cannot:?}"
    );
}
