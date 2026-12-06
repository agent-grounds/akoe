//! The rest of a mail thread's shape says what the mail says, and invents
//! nothing: its title is its current first message's subject, Akoe's own first
//! by its `Date` however late its Sent copy is filed; it has no
//! link; a message's `when` is its `Date`, or its server's receipt where that
//! is missing or unreadable; members are ordered, and the row moved, by the
//! server's receipt; the words are the first plain part or else the HTML as
//! text, and the files are the named parts, never an inline logo
//! (§FS-interfaces.3.4); a thread with no subject says so, and a message's
//! words are whole, line ends included (§FS-interfaces.3.4.1).

use std::time::Duration;

use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{ImapConfig, Mail};
use serde_json::{Value, json};

use super::world::{
    ALL_DELIVERED, OWNER, SUPPLIER, World, descriptor, find, from_now, ids, messages_of, to_owner,
    words,
};
use crate::sending::eventually;

fn mail(id: &str, subject: &str, text: &str) -> Mail {
    Mail::new()
        .id(id)
        .from(SUPPLIER)
        .to(OWNER)
        .subject(subject)
        .text(text)
}

fn whens(c: &Value) -> Vec<&str> {
    messages_of(c)
        .iter()
        .map(|m| m["when"].as_str().unwrap())
        .collect()
}

#[test]
fn the_title_is_the_subject_of_the_current_first_message() {
    // §FS-interfaces.3.4: it changes when an older message joins or the first one leaves.
    let w = World::started();
    let reply = mail("<b2@supplier.example.org>", "Re: Crates", "Twelve.")
        .in_reply_to("<a1@supplier.example.org>");
    w.deliver("INBOX", &reply, "2026-12-01T09:00:00Z");
    let answer = w.refresh();
    assert_eq!(find(&answer, "k1")["title"], "Re: Crates");
    assert!(
        find(&answer, "k1").get("url").is_none(),
        "no message: links"
    );
    // Another client files the older question here, keeping its receipt time.
    let question = mail("<a1@supplier.example.org>", "Crates", "How many?");
    let uid = w.deliver("INBOX", &question, "2026-12-01T08:00:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1"]);
    assert_eq!(find(&answer, "k1")["title"], "Crates");
    assert_eq!(words(find(&answer, "k1")), ["How many?", "Twelve."]);
    // §FS-record.6.3: the deleted first message leaves the row k1 with a new first
    // message and title, which ephor, recognising a thread by it, reads as a new thread.
    w.peers.imap.expunge("INBOX", uid);
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1"]);
    assert_eq!(find(&answer, "k1")["title"], "Re: Crates");
    assert_eq!(words(find(&answer, "k1")), ["Twelve."]);
}

#[test]
fn akoes_first_mail_titles_its_thread_however_late_its_sent_copy_is_filed() {
    // §FS-interfaces.3.4.1: the first message by its place titles the thread, Akoe's own by
    // its Date, so an auto-reply received before the late filing never takes the title.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let refused = Action::No("[OVERQUOTA] try later".into());
    w.peers.imap.fault(Fault::new("APPEND", refused));
    w.d.start().unwrap();
    let crates = ["--to", SUPPLIER, "--subject", "Crates"];
    let (code, sent) = w.send("crates-1", "How many crates can you sell?", &crates);
    assert_eq!(code, 0, "{sent}");
    eventually("the failed filing", || {
        w.peers.imap.log().count("APPEND") == 1
    });
    let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
    let id = data
        .lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .expect("the mail carries its Message-ID")
        .trim()
        .to_owned();
    let auto = to_owner(
        "<auto1@supplier.example.org>",
        SUPPLIER,
        "Automatic reply: Crates",
        "Away.",
    )
    .in_reply_to(&id)
    .references(&id);
    w.deliver("INBOX", &auto, &from_now(1));
    let before = w.refresh();
    assert_eq!(
        words(find(&before, "k1")),
        ["How many crates can you sell?", "Away."]
    );
    assert_eq!(find(&before, "k1")["title"], "Crates");
    // The pass after a restart files the copy two seconds after the auto-reply arrived.
    std::thread::sleep(Duration::from_millis(2100));
    w.d.restart().unwrap();
    eventually("the Sent copy", || {
        let sent = w.peers.imap.folder("Sent");
        sent.is_some_and(|f| !f.messages.is_empty())
    });
    let after = w.refresh();
    assert_eq!(
        words(find(&after, "k1")),
        ["How many crates can you sell?", "Away."]
    );
    assert_eq!(find(&after, "k1")["title"], "Crates");
}

#[test]
fn a_late_mail_comes_last_and_moves_the_row_whatever_its_date_says() {
    // §FS-interfaces.3.4: `when` is the Date header; order and updated_at the server's receipt.
    let w = World::started();
    let first = mail("<a1@supplier.example.org>", "Crates", "How many?")
        .date("Tue, 01 Dec 2026 09:00:00 +0000");
    let late = mail("<a2@supplier.example.org>", "Re: Crates", "Sent Monday.")
        .in_reply_to("<a1@supplier.example.org>")
        .date("Mon, 30 Nov 2026 08:00:00 +0000");
    let undated = mail("<a3@supplier.example.org>", "Re: Crates", "No date.")
        .in_reply_to("<a2@supplier.example.org>");
    let unreadable = mail("<a4@supplier.example.org>", "Re: Crates", "Bad date.")
        .in_reply_to("<a3@supplier.example.org>")
        .date("sometime soon");
    w.deliver("INBOX", &first, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &late, "2026-12-01T10:00:00Z");
    w.deliver("INBOX", &undated, "2026-12-01T11:00:00Z");
    w.deliver("INBOX", &unreadable, "2026-12-01T12:00:00Z");
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    assert_eq!(
        words(k1),
        ["How many?", "Sent Monday.", "No date.", "Bad date."]
    );
    assert_eq!(
        whens(k1),
        [
            "2026-12-01T09:00:00Z",
            "2026-11-30T08:00:00Z",
            "2026-12-01T11:00:00Z",
            "2026-12-01T12:00:00Z"
        ]
    );
    assert_eq!(k1["updated_at"], "2026-12-01T12:00:00Z");
}

#[test]
fn a_time_akoe_cannot_hold_leaves_no_read_unfinished() {
    // §FS-interfaces.3.4.1: a Date past 2262 cannot be read, so `when` is the receipt; a
    // receipt before 1677, from a broken import, is the earliest Akoe holds, so it comes first.
    let w = World::started();
    let future = mail("<t1@supplier.example.org>", "Crates", "From 2300.")
        .date("Mon, 1 Jan 2300 00:00:00 +0000");
    let imported = mail("<t2@supplier.example.org>", "Re: Crates", "Imported.")
        .in_reply_to("<t1@supplier.example.org>")
        .date("Tue, 01 Dec 2026 10:00:00 +0000");
    w.deliver("INBOX", &future, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &imported, "1601-01-01T00:00:00Z");
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    assert_eq!(words(k1), ["Imported.", "From 2300."]);
    assert_eq!(whens(k1), ["2026-12-01T10:00:00Z", "2026-12-01T09:00:00Z"]);
    assert_eq!(k1["updated_at"], "2026-12-01T09:00:00Z");
}

#[test]
fn words_are_the_first_plain_part_or_the_html_and_files_are_the_named_parts() {
    // §FS-interfaces.3.4: an inline logo is no file, and `[]` says a mail carries none.
    let w = World::started();
    let both = mail("<m1@supplier.example.org>", "Both", "Plain words.").html("<p>Rich words.</p>");
    let html = Mail::new()
        .id("<m2@supplier.example.org>")
        .from(SUPPLIER)
        .to(OWNER)
        .subject("Html")
        .html("<p>Thanks, <b>confirmed</b>.</p><img src=\"cid:logo@supplier.example.org\">")
        .inline_image("logo@supplier.example.org", "image/png", b"\x89PNG");
    let invoice = mail("<m3@supplier.example.org>", "Invoice", "Attached.").attach(
        "invoice.pdf",
        "application/pdf",
        b"%PDF",
    );
    for (n, m) in [both, html, invoice].iter().enumerate() {
        w.deliver("INBOX", m, &format!("2026-12-01T09:0{n}:00Z"));
    }
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1", "k2", "k3"]);
    assert_eq!(words(find(&answer, "k1")), ["Plain words."]);
    let k2 = messages_of(find(&answer, "k2"))[0].clone();
    assert!(
        k2["text"].as_str().unwrap().contains("Thanks, confirmed."),
        "{k2}"
    );
    assert_eq!(k2["attachments"], json!([]), "the logo is drawn inline");
    let k1 = &messages_of(find(&answer, "k1"))[0];
    assert_eq!(k1["attachments"], json!([]));
    let k3 = &messages_of(find(&answer, "k3"))[0];
    assert_eq!(
        k3["attachments"],
        json!([{"name": "invoice.pdf", "media_type": "application/pdf", "size": 4}])
    );
}

#[test]
fn a_thread_with_no_subject_or_only_space_is_titled_no_subject() {
    // §FS-interfaces.3.4.1: "`(no subject)` where that message has none, or one of only space".
    let w = World::started();
    let none = Mail::new()
        .id("<n1@supplier.example.org>")
        .from(SUPPLIER)
        .to(OWNER)
        .text("Ten crates.");
    let blank = mail("<n2@supplier.example.org>", "   ", "Twelve crates.");
    w.deliver("INBOX", &none, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &blank, "2026-12-01T09:01:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1", "k2"]);
    assert_eq!(find(&answer, "k1")["title"], "(no subject)");
    assert_eq!(find(&answer, "k2")["title"], "(no subject)");
}

#[test]
fn a_mail_message_s_words_are_whole_and_a_stale_refusal_trims_them() {
    // §FS-interfaces.3.4.1: such as "Ten crates.\r\n"; a stale refusal's quote is trimmed.
    let w = World::started();
    w.deliver(
        "INBOX",
        &mail("<w1@supplier.example.org>", "Crates", "How many?"),
        "2026-12-01T09:00:00Z",
    );
    let drafted_on = descriptor(find(&w.refresh(), "k1"));
    let newer = mail("<w2@supplier.example.org>", "Re: Crates", "Ten crates.")
        .in_reply_to("<w1@supplier.example.org>");
    w.deliver("INBOX", &newer, "2026-12-01T10:00:00Z");
    let answer = w.refresh();
    let texts: Vec<&str> = messages_of(find(&answer, "k1"))
        .iter()
        .map(|m| m["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["How many?\r\n", "Ten crates.\r\n"]);
    assert_eq!(
        w.reply(&drafted_on, "Twelve."),
        (
            0,
            json!({"status": "refused", "note": "mail-me: stale: newer message from \
                orders@supplier.example.org: \"Ten crates.\"; nothing sent"})
        )
    );
}
