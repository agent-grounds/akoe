//! The owner's mail filed into a split account's scope's own `sent`, which
//! that scope reads beside the Sent folder Akoe files into: it is the newest
//! message a reply answers while the answer shows it, and no read of another
//! scope takes it away (§FS-record.7.3, §FS-sending.11.1).

use akoe_testkit::ephor::source_block;
use akoe_testkit::{ImapConfig, Mail};
use serde_json::{Value, json};

use super::split::split_sent;
use super::world::{
    OWNER, SUPPLIER, World, descriptor, find, from_now, ids, messages_of, to_owner, words,
};

/// The label's source declaring `sent = "Sent/Sourcing"`, started, its thread
/// k1 holding lead 12 and the supplier's quote; and the owner's answer, from a
/// phone whose sourcing identity files into Sent/Sourcing, Cc Carol, with the
/// time it was received at, not yet delivered.
fn sourcing_thread() -> (World, Value, Mail, String) {
    let mut w = World::with(ImapConfig::default(), &split_sent(Some("Sent/Sourcing")));
    w.peers.imap.create("Archive/Sourcing", 10);
    w.peers.imap.create("Sent/Sourcing", 12);
    w.d.start().unwrap();
    let sourcing = source_block("mail-me-sourcing", "akoe-forge", "mail-me", "sourcing", 60);
    let lead = [
        "--to",
        SUPPLIER,
        "--subject",
        "Lead 12",
        "--label",
        "suppliers",
    ];
    let (code, out) = w.send("lead-12", "Can you quote 40 crates?", &lead);
    assert_eq!(code, 0, "{out}");
    let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
    let id = data
        .lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .expect("the mail carries its Message-ID")
        .trim()
        .to_owned();
    let quote = to_owner(
        "<q1@supplier.example.org>",
        SUPPLIER,
        "Re: Lead 12",
        "Four euros a crate.",
    )
    .in_reply_to(&id)
    .references(&id);
    w.deliver("INBOX", &quote, &from_now(60));
    let phone = Mail::new()
        .id("<p1@example.org>")
        .from(OWNER)
        .to(SUPPLIER)
        .cc("carol@supplier.example.org")
        .subject("Re: Lead 12")
        .in_reply_to("<q1@supplier.example.org>")
        .references(&format!("{id} <q1@supplier.example.org>"))
        .text("Carol, please join.");
    (w, sourcing, phone, from_now(120))
}

/// What `send --reply-to` on the label's source's k1, whose newest message is
/// the owner's answer, submitted, once accepted.
fn answer_k1(w: &World, k1: &Value) -> String {
    assert_eq!(
        words(k1).last().map(String::as_str),
        Some("Carol, please join.")
    );
    let newest = messages_of(k1).last().map(|m| &m["mine"]);
    assert_eq!(newest, Some(&json!(true)), "{k1:#}");
    let target = descriptor(k1).to_string();
    let (code, out) = w.send("k1-reply", "Forty, then.", &["--reply-to", &target]);
    assert_eq!(code, 0, "{out}");
    String::from_utf8_lossy(&w.peers.smtp.submissions()[1].data).into_owned()
}

/// Asserts `data` answers the owner's answer, to its `To` with its `Cc`.
fn answers_the_owners_answer(data: &str) {
    for line in [
        "In-Reply-To: <p1@example.org>",
        "To: orders@supplier.example.org",
        "Cc: carol@supplier.example.org",
    ] {
        assert!(data.contains(line), "no {line:?} in {data}");
    }
}

#[test]
fn a_reply_answers_the_owners_mail_held_only_in_the_label_sources_own_sent_folder() {
    // §FS-record.7.3: a scope reads "its own `sent`" beside the one Akoe files into;
    // §FS-sending.11.1: "The newest message is the newest one the answer shows", and the
    // owner's own goes to "that message's `To`, with its `Cc` as Cc".
    let (w, sourcing, phone, at) = sourcing_thread();
    w.deliver("Sent/Sourcing", &phone, &at);
    let rooms = w.messages_of(&sourcing).unwrap();
    answers_the_owners_answer(&answer_k1(&w, find(&rooms, "k1")));
    // The owner's mail stays where the label's source reads it, shown in k1.
    let rooms = w.messages_of(&sourcing).unwrap();
    let shown = words(find(&rooms, "k1"));
    assert!(
        shown.iter().any(|t| t == "Carol, please join."),
        "{shown:?}"
    );
}

#[test]
fn the_other_sources_read_never_takes_the_owners_mail_from_the_label_sources_own_sent() {
    // §FS-record.7.3: the label's source reads Sent/Sourcing, so the direct source's read,
    // after the owner deletes the copy sent to themselves, takes nothing from it, and the
    // reply answers "the newest one the answer shows" (§FS-sending.11.1).
    let (w, sourcing, phone, at) = sourcing_thread();
    w.deliver("Sent/Sourcing", &phone, &at);
    let own = w.deliver("INBOX", &phone, &at);
    let rooms = w.messages_of(&sourcing).unwrap();
    w.peers.imap.expunge("INBOX", own);
    assert_eq!(ids(&w.refresh()), Vec::<String>::new());
    answers_the_owners_answer(&answer_k1(&w, find(&rooms, "k1")));
}

#[test]
fn a_mail_moved_into_the_label_sources_own_sent_is_still_the_one_a_reply_answers() {
    // §FS-sending.11.1: "A mail moved to another folder the scope reads ... is not deleted":
    // the owner's answer is filed from INBOX into Sent/Sourcing, which the direct source,
    // reading before the reply, does not read (§FS-record.7.3).
    let (w, sourcing, phone, at) = sourcing_thread();
    let own = w.deliver("INBOX", &phone, &at);
    let rooms = w.messages_of(&sourcing).unwrap();
    w.peers.imap.expunge("INBOX", own);
    w.deliver("Sent/Sourcing", &phone, &at);
    assert_eq!(ids(&w.refresh()), Vec::<String>::new());
    answers_the_owners_answer(&answer_k1(&w, find(&rooms, "k1")));
}
