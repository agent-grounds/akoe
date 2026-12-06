//! ephor's reply through `akoe-forge`, killed at each point of its attempt on
//! a synthetic IMAP account: the SMTP peer counts every message whose `DATA`
//! began. Admitted and never marked, the reply is `rejected` and ephor's saved
//! send goes out as a new operation; marked, it is `unknown`, the saved send
//! replayed is answered `unknown` with no session, the thread is blocked, and
//! a person's finding of `sent` answers it `accepted` (§FS-sending.2,
//! §FS-sending.3, §FS-sending.5.1, §FS-sending.9). Either way the reply was in
//! the ledger, its words frozen, before any SMTP session opened
//! (§FS-sending.1).

use serde_json::{Value, json};

use super::{
    KILL_AT, MailWorld, attention, died, eventually, forge_messages, forge_reply, operation,
};

/// The words of ephor's saved send.
const TEXT: &str = "Ten crates, please.";

/// The supplier's mail in INBOX, read once through ephor's `messages`, then
/// ephor's reply on its descriptor with `akoed` set to die at `point`, and
/// `akoed` started again. Returns the world and the descriptor ephor holds.
fn killed_at(point: &str) -> (MailWorld, Value) {
    let mut w = MailWorld::new();
    w.supplier_mail("<o1@supplier.example.org>", 0, "How many crates?");
    w.d.start().unwrap();
    let read = forge_messages(&w.d, "mail-me");
    assert_eq!(read.code, 0, "{read:?}");
    assert_eq!(read.out[0]["id"], "k1", "{read:?}");
    let target = read.out[0]["threads"][0]["reply"].clone();
    assert!(
        target.is_object(),
        "a live thread carries a descriptor: {read:?}"
    );
    w.d.stop().unwrap();
    w.d.start_with(&[(KILL_AT, point)]).unwrap();
    let killed = forge_reply(&w.d, "mail-me", &target, TEXT);
    assert_eq!(killed.code, 69, "{point}: {killed:?}");
    assert!(
        killed.err.contains("connection closed"),
        "{point}: {killed:?}"
    );
    died(&mut w.d, point);
    w.d.start().unwrap();
    (w, target)
}

fn unknown() -> Value {
    json!({"status": "unknown", "note":
        "mail-me: operation 1 may have reached the network; resolve it with akoe resolve"})
}

#[test]
fn a_reply_killed_after_its_submission_is_unknown_and_its_replay_submits_nothing() {
    // §FS-sending.2: found in flight after a kill, unknown, and not attempted again.
    let (w, target) = killed_at("after-submit");
    assert_eq!(w.submissions(), 1, "the SMTP peer received the message");
    let op = operation(&w.d, "mail-me", &["1"]);
    assert_eq!(op.code, 6, "{op:?}");
    assert_eq!(
        (&op.out["outcome"], &op.out["kind"]),
        (&json!("unknown"), &json!("reply"))
    );
    // §FS-sending.3: the Message-ID Akoe set is the evidence a person checks.
    let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
    let id = op.out["native_id"]
        .as_str()
        .expect("set before the submission");
    assert!(
        data.contains(&format!("Message-ID: {id}")),
        "{id} in {data}"
    );
    // §FS-interfaces.8: the unknown recovery recorded asks for the person.
    let asks = attention(&w.d);
    assert_eq!(asks["needs_response"], true, "{asks}");
    let items = &asks["matters"][0]["data"]["items"];
    assert_eq!(
        (&items[0]["item"], &items[0]["operation"]),
        (&json!("operation"), &json!(1))
    );
    assert_eq!(
        items[0]["resolve"],
        "sudo -u akoe akoe resolve mail-me 1 sent|not-sent"
    );
    assert_eq!(
        items[0]["row"], "mail-me:k1",
        "the ephor row whose send it is: {asks}"
    );
    // §FS-sending.5.1: ephor's saved send, replayed, is answered from the ledger.
    let replay = forge_reply(&w.d, "mail-me", &target, TEXT);
    assert_eq!((replay.code, &replay.out), (0, &unknown()), "{replay:?}");
    // §FS-sending.3: any other reply on the thread is refused, naming it.
    let other = forge_reply(&w.d, "mail-me", &target, "Twelve crates.");
    let blocked = json!({"status": "refused", "note":
        "mail-me: blocked: operation 1 may have been accepted; nothing sent"});
    assert_eq!((other.code, &other.out), (0, &blocked), "{other:?}");
    assert_eq!(w.submissions(), 1, "the replay opened no session");
    assert_eq!(w.peers.smtp.submissions().len(), 1);
    // §FS-sending.5.1: an unknown a person found sent is success.
    let found = super::akoe(&w.d, &["resolve", "mail-me", "1", "sent"]);
    assert_eq!(found.code, 0, "{found:?}");
    let replay = forge_reply(&w.d, "mail-me", &target, TEXT);
    assert_eq!(
        (replay.code, &replay.out),
        (0, &json!({"status": "accepted"}))
    );
    assert_eq!(w.submissions(), 1, "found sent, so never sent again");
    assert_eq!(attention(&w.d), json!({"v": 1, "matters": []}));
}

#[test]
fn a_reply_killed_once_marked_is_unknown_whether_or_not_it_was_submitted() {
    // §FS-sending.9: Akoe never makes a second attempt for an operation.
    for (point, reached) in [("after-mark", 0), ("before-outcome-commit", 1)] {
        let (w, target) = killed_at(point);
        assert_eq!(w.submissions(), reached, "{point}");
        let op = operation(&w.d, "mail-me", &["1"]);
        assert_eq!(
            (op.code, &op.out["outcome"]),
            (6, &json!("unknown")),
            "{point}"
        );
        let replay = forge_reply(&w.d, "mail-me", &target, TEXT);
        assert_eq!((replay.code, &replay.out), (0, &unknown()), "{point}");
        assert_eq!(w.submissions(), reached, "{point}: nothing resubmitted");
    }
}

#[test]
fn a_reply_killed_after_admission_is_rejected_and_its_replay_is_sent_once() {
    // §FS-sending.5.1: a rejected operation's words, asked again, are a new operation.
    let (w, target) = killed_at("after-admit");
    assert_eq!(w.submissions(), 0);
    let op = operation(&w.d, "mail-me", &["1"]);
    assert_eq!(
        (op.code, &op.out["outcome"]),
        (3, &json!("rejected")),
        "{op:?}"
    );
    let replay = forge_reply(&w.d, "mail-me", &target, TEXT);
    assert_eq!(
        (replay.code, &replay.out),
        (0, &json!({"status": "accepted"}))
    );
    assert_eq!(w.submissions(), 1);
    let op = operation(&w.d, "mail-me", &["2"]);
    assert_eq!(
        (op.code, &op.out["outcome"]),
        (0, &json!("accepted")),
        "{op:?}"
    );
    eventually("the Sent copy", || {
        (w.peers.imap.folder("Sent").map_or(0, |f| f.messages.len()) == 1).then_some(())
    });
    let again = forge_reply(&w.d, "mail-me", &target, TEXT);
    assert_eq!(
        (again.code, &again.out),
        (0, &json!({"status": "accepted"}))
    );
    assert_eq!(w.submissions(), 1, "the accepted reply is never sent twice");
}

#[test]
fn a_reply_is_in_the_ledger_before_any_smtp_session_and_its_words_are_frozen() {
    // §FS-sending.1's example: the reply is in mail-me's ledger, and only then the SMTP session.
    let (w, target) = killed_at("after-admit");
    assert_eq!(
        w.peers.smtp.connections(),
        0,
        "akoed died before any session"
    );
    let op = operation(&w.d, "mail-me", &["1"]);
    assert_eq!(
        (&op.out["kind"], &op.out["conversation"]),
        (&json!("reply"), &json!("k1")),
        "{op:?}"
    );
    assert!(op.out["admitted_at"].is_string(), "{op:?}");
    assert_eq!(op.out.get("attempted_at"), None, "never attempted: {op:?}");
    // Sent again, operation 2 holds those exact bytes at the thread's generation.
    let sent = forge_reply(&w.d, "mail-me", &target, TEXT);
    assert_eq!((sent.code, &sent.out), (0, &json!({"status": "accepted"})));
    let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
    assert!(data.contains(TEXT), "{data}");
    let other = forge_reply(&w.d, "mail-me", &target, "Ten crates, please!");
    let frozen = json!({"status": "refused", "note":
        "mail-me: stale: operation 2 was accepted: \"Ten crates, please.\"; nothing sent"});
    assert_eq!((other.code, &other.out), (0, &frozen), "{other:?}");
    assert_eq!(w.peers.smtp.submissions().len(), 1, "one message sent");
}
