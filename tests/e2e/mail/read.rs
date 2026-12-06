//! Mail is read at refresh, and the read leaves no trace: `messages` reads the
//! declared folders from the server at that moment with `EXAMINE` and
//! `BODY.PEEK`, keeps no body and holds no connection between refreshes
//! (§FS-record.1.1, §FS-record.5); the read is the observation, so it finds
//! mail read on the phone while Akoe was down, and a read that does not
//! finish fails the source (§FS-record.1.2, §FS-record.1.2.1). What it
//! answers is ephor's conversation: one author's two mails at one second are
//! told apart, no unit carries `terminal`, and a scope with no unit that is
//! not retired answers `[]` (§FS-interfaces.3.1).

use std::path::Path;

use akoe_testkit::ephor;
use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{ImapConfig, Mail};
use serde_json::Value;

use super::world::{
    ALL_DELIVERED, OWNER, SUPPLIER, World, block, find, ids, messages_of, to_owner, words,
};

/// The supplier's question, which asks for a read receipt.
fn question() -> Mail {
    to_owner(
        "<a1@supplier.example.org>",
        SUPPLIER,
        "Seed potatoes",
        "How many crates for March?",
    )
    .header("Disposition-Notification-To", SUPPLIER)
}

/// Every file under `dir` whose bytes hold `words`.
fn files_holding(dir: &Path, words: &str) -> Vec<String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files_holding(&path, words));
        } else if let Ok(bytes) = std::fs::read(&path)
            && bytes.windows(words.len()).any(|w| w == words.as_bytes())
        {
            out.push(path.display().to_string());
        }
    }
    out
}

#[test]
fn a_refresh_reads_the_server_now_and_leaves_no_trace_a_contact_could_see() {
    // §FS-record.5: the supplier's mail stays unread, and no read receipt goes out.
    let w = World::started();
    let uid = w.deliver("INBOX", &question(), "2026-12-01T09:00:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1"]);
    assert_eq!(words(find(&answer, "k1")), ["How many crates for March?"]);
    let inbox = w.peers.imap.folder("INBOX").unwrap();
    let held = inbox.messages.iter().find(|m| m.uid == uid).unwrap();
    assert!(held.flags.is_empty(), "nothing flagged: {:?}", held.flags);
    assert!(w.peers.smtp.submissions().is_empty(), "no read receipt");
    let log = w.peers.imap.log();
    for read in ["EXAMINE", "UID SEARCH", "UID FETCH"] {
        assert!(log.count(read) > 0, "{read} in {:?}", log.lines());
    }
    for act in [
        "SELECT",
        "STORE",
        "UID STORE",
        "APPEND",
        "EXPUNGE",
        "UID MOVE",
        "COPY",
    ] {
        assert_eq!(log.count(act), 0, "{act} in {:?}", log.lines());
    }
    let fetches = log.starting("UID FETCH");
    assert!(
        fetches.iter().any(|f| f.contains("BODY.PEEK[]")),
        "{fetches:?}"
    );
    let unpeeked = |f: &String| {
        let rest = f.replace("BODY.PEEK[", "").replace("RFC822.SIZE", "");
        rest.contains("BODY[") || rest.contains("RFC822")
    };
    assert!(
        !fetches.iter().any(unpeeked),
        "every fetch peeks: {fetches:?}"
    );
    // §FS-record.1.1: between refreshes no connection is held, and no file holds the words.
    for c in log.connections() {
        assert_eq!(log.on(c).last().map(String::as_str), Some("LOGOUT"));
    }
    assert!(files_holding(w.d.home(), "How many crates").is_empty());
    assert_eq!(
        words(find(&w.refresh(), "k1")).len(),
        1,
        "the next refresh reads them again"
    );
}

#[test]
fn mail_the_owner_read_on_the_phone_while_akoe_was_down_is_listed() {
    // §FS-record.1.2: the read does not start from the next UID or depend on \Seen.
    let mut w = World::started();
    w.deliver("INBOX", &question(), "2026-12-01T09:00:00Z");
    assert_eq!(ids(&w.refresh()), ["k1"]);
    w.d.stop().unwrap();
    let later = to_owner(
        "<a2@supplier.example.org>",
        SUPPLIER,
        "Invoice 12",
        "The invoice is attached.",
    );
    w.peers
        .imap
        .deliver_with_flags("INBOX", later.build(), "2026-12-01T10:00:00Z", &["\\Seen"]);
    w.d.start().unwrap();
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1", "k2"]);
    assert_eq!(words(find(&answer, "k2")), ["The invoice is attached."]);
}

#[test]
fn a_read_cut_before_sent_fails_the_source_rather_than_hide_the_reply() {
    // §FS-record.1.2: the Inbox alone would show the thread as waiting.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    w.deliver("INBOX", &question(), "2026-12-01T09:00:00Z");
    let reply = Mail::new()
        .id("<o1@example.org>")
        .from(OWNER)
        .to(SUPPLIER)
        .subject("Re: Seed potatoes")
        .in_reply_to("<a1@supplier.example.org>")
        .date("Tue, 01 Dec 2026 09:30:00 +0000")
        .text("Ten crates.");
    w.deliver("Sent", &reply, "2026-12-01T09:30:00Z");
    w.peers
        .imap
        .fault(Fault::new("EXAMINE \"Sent\"", Action::Drop));
    w.d.start().unwrap();
    // §FS-interfaces.1.1.1: the line reaches ephor with a word its picker reads.
    let (code, line) = w.messages().unwrap_err();
    assert_eq!(line, "mail-me: cannot vouch: read of Sent did not finish");
    assert_eq!(code, 1);
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    assert_eq!(words(k1), ["How many crates for March?", "Ten crates."]);
    let mine: Vec<bool> = super::world::messages_of(k1)
        .iter()
        .map(|m| m["mine"].as_bool().unwrap())
        .collect();
    assert_eq!(mine, [false, true]);
}

#[test]
fn a_refused_body_fetch_fails_the_source_rather_than_drop_the_answer() {
    // §FS-record.1.2: a fetch the server answers NO is no message gone, and
    // the owner's question alone would show the thread waiting on the supplier.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let question = Mail::new()
        .id("<o1@example.org>")
        .from(OWNER)
        .to(SUPPLIER)
        .subject("Order 12")
        .date("Tue, 01 Dec 2026 09:00:00 +0000")
        .text("Is order 12 ready?");
    w.deliver("Sent", &question, "2026-12-01T09:00:00Z");
    let answer = to_owner(
        "<b1@supplier.example.org>",
        SUPPLIER,
        "Re: Order 12",
        "Ready on Friday.",
    )
    .in_reply_to("<o1@example.org>");
    w.deliver("INBOX", &answer, "2026-12-01T09:30:00Z");
    let refused = Action::No("Command Error. 12".into());
    w.peers
        .imap
        .fault(Fault::new("UID FETCH 1 (UID BODY.PEEK[])", refused));
    w.d.start().unwrap();
    let (code, line) = w.messages().unwrap_err();
    assert_eq!(line, "mail-me: cannot vouch: read of INBOX did not finish");
    assert_eq!(code, 1);
    let answer = w.refresh();
    assert_eq!(
        words(find(&answer, "k1")),
        ["Is order 12 ready?", "Ready on Friday."]
    );
}

/// Each message's `when`, in order.
fn whens(conversation: &Value) -> Vec<&str> {
    messages_of(conversation)
        .iter()
        .map(|m| m["when"].as_str().unwrap())
        .collect()
}

#[test]
fn one_author_s_two_mails_at_one_second_are_told_apart_the_same_every_refresh() {
    // §FS-interfaces.3.1: no author has two messages at the same instant in one unit.
    let w = World::started();
    let first = to_owner(
        "<o12@supplier.example.org>",
        SUPPLIER,
        "Order 12",
        "Can you confirm order 12?",
    );
    let second = to_owner(
        "<o13@supplier.example.org>",
        SUPPLIER,
        "Re: Order 12",
        "And order 13?",
    )
    .in_reply_to("<o12@supplier.example.org>");
    w.deliver("INBOX", &first, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &second, "2026-12-01T09:00:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1"]);
    let k1 = find(&answer, "k1");
    assert_eq!(words(k1), ["Can you confirm order 12?", "And order 13?"]);
    let told_apart = ["2026-12-01T09:00:00Z", "2026-12-01T09:00:01Z"];
    assert_eq!(whens(k1), told_apart, "{k1:#}");
    assert_eq!(
        whens(find(&w.refresh(), "k1")),
        told_apart,
        "the same again"
    );
    // §FS-interfaces.3.1: ephor reads `terminal` only from a matter, never a conversation.
    assert!(k1.get("terminal").is_none(), "{k1:#}");
    for m in messages_of(k1) {
        assert!(m.get("terminal").is_none(), "{m:#}");
    }
}

#[test]
fn a_scope_with_no_unit_that_is_not_retired_answers_an_empty_list() {
    // §FS-interfaces.3.1: `[]` only when the scope holds no unit that is not retired.
    let w = World::started();
    let empty = || {
        let request = ephor::messages(&block(), "").to_string();
        let out = w.d.forge(&["messages"], &request).unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
    };
    assert_eq!(empty(), "[]", "an empty INBOX");
    let order = to_owner(
        "<o12@supplier.example.org>",
        SUPPLIER,
        "Order 12",
        "Can you confirm order 12?",
    );
    w.deliver("INBOX", &order, "2026-12-01T09:00:00Z");
    assert_eq!(ids(&w.refresh()), ["k1"]);
    let (code, out, err) = w.akoe(&["retire", "mail-me:k1"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(empty(), "[]", "its only thread retired");
}
