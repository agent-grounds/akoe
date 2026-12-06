//! The owner's mail that a list sends back: a list that rewrites `From` for
//! DMARC returns the owner's post under the same `Message-ID`, with the list as
//! its author, a subject tag and a footer. The owner's mail is captured from
//! Sent, so the list's copy never makes it someone else's (§FS-record.6.1),
//! and Akoe's own reads the same before the list's copy is read and after
//! (§FS-interfaces.3.4, §FS-interfaces.3.4.1).

use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{ImapConfig, Mail};
use serde_json::Value;

use super::own::{eventually, identities};
use super::world::{ALL_DELIVERED, World, descriptor, find, from_now, messages_of};

const LIST: &str = "growers@lists.example.org";

fn mine(c: &Value) -> Vec<bool> {
    messages_of(c)
        .iter()
        .map(|m| m["mine"].as_bool().unwrap())
        .collect()
}

/// The `Message-ID` of the mail Akoe submitted last.
fn submitted_id(w: &World) -> String {
    let sent = w.peers.smtp.submissions();
    let data = String::from_utf8_lossy(&sent.last().unwrap().data).into_owned();
    data.lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .expect("the mail carries its Message-ID")
        .trim()
        .to_owned()
}

/// The list's copy of the owner's mail `id`, its `From` rewritten.
fn list_copy(id: &str, subject: &str, text: &str) -> Mail {
    Mail::new()
        .id(id)
        .from(&format!("Owner via Growers <{LIST}>"))
        .to(LIST)
        .subject(&format!("[Growers] {subject}"))
        .header("List-Post", &format!("<mailto:{LIST}>"))
        .text(&format!("{text}\n-- \nGrowers list footer"))
}

#[test]
fn akoes_post_to_a_list_reads_the_same_after_the_list_sends_it_back() {
    // §FS-record.6.1: the owner's mail is captured "from the Sent folder".
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    w.d.start().unwrap();
    let post = ["--to", LIST, "--subject", "Seed swap Saturday"];
    let (code, sent) = w.send("seed-swap", "Bring your spare seed potatoes.", &post);
    assert_eq!(code, 0, "{sent}");
    eventually("the Sent copy", || {
        w.peers
            .imap
            .folder("Sent")
            .is_some_and(|f| !f.messages.is_empty())
    });
    let before = w.refresh();
    let k1 = find(&before, "k1").clone();
    assert_eq!(mine(&k1), [true]);
    let id = submitted_id(&w);
    let back = list_copy(&id, "Seed swap Saturday", "Bring your spare seed potatoes.");
    w.deliver("INBOX", &back, &from_now(2));
    let after = w.refresh();
    let read = find(&after, "k1");
    assert_eq!(mine(read), [true], "{read:#}");
    assert_eq!(identities(read), identities(&k1));
    assert_eq!(read["title"], k1["title"]);
    assert_eq!(read["updated_at"], k1["updated_at"]);
}

#[test]
fn akoes_reply_unfiled_and_then_sent_back_by_the_list_reads_the_same() {
    // §FS-interfaces.3.4.1: Akoe's own mail shows the same words before its Sent copy is
    // read and after, and the list's copy beside it changes nothing.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let ana = Mail::new()
        .id("<g1@example.com>")
        .from("Ana <ana@example.com>")
        .to(LIST)
        .subject("Seed swap Saturday")
        .header("List-Post", &format!("<mailto:{LIST}>"))
        .date("Tue, 01 Dec 2026 09:00:00 +0000")
        .text("Who has spare seed potatoes?");
    w.deliver("INBOX", &ana, "2026-12-01T09:00:00Z");
    // The first filing of the Sent copy fails; a restart's pass files it.
    w.peers.imap.fault(Fault::new(
        "APPEND",
        Action::No("[OVERQUOTA] try later".into()),
    ));
    w.d.start().unwrap();
    let target = descriptor(find(&w.refresh(), "k1"));
    let (code, answer) = w.reply(&target, "I have five kilos.");
    assert_eq!(code, 0, "{answer}");
    eventually("the failed filing", || {
        w.peers.imap.log().count("APPEND") == 1
    });
    let before = w.refresh();
    let k1 = find(&before, "k1").clone();
    assert_eq!(mine(&k1), [false, true]);
    let id = submitted_id(&w);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    w.d.restart().unwrap();
    eventually("the Sent copy", || {
        w.peers
            .imap
            .folder("Sent")
            .is_some_and(|f| !f.messages.is_empty())
    });
    let back = list_copy(&id, "Re: Seed swap Saturday", "I have five kilos.")
        .in_reply_to("<g1@example.com>")
        .references("<g1@example.com>");
    w.deliver("INBOX", &back, &from_now(2));
    let after = w.refresh();
    let read = find(&after, "k1");
    assert_eq!(mine(read), [false, true], "{read:#}");
    assert_eq!(identities(read), identities(&k1));
    assert_eq!(read["updated_at"], k1["updated_at"]);
}

#[test]
fn akoes_reply_sent_back_by_the_list_before_its_sent_copy_is_filed_reads_the_same() {
    // §FS-interfaces.3.4.1: Akoe's own mail shows the same words before its Sent copy is
    // read and after; §FS-record.6.1: a list's copy, read while the filing waits on its
    // next pass, never makes the owner's reply the list's.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let ana = Mail::new()
        .id("<g1@example.com>")
        .from("Ana <ana@example.com>")
        .to(LIST)
        .subject("Seed swap Saturday")
        .header("List-Post", &format!("<mailto:{LIST}>"))
        .date("Tue, 01 Dec 2026 09:00:00 +0000")
        .text("Who has spare seed potatoes?");
    w.deliver("INBOX", &ana, "2026-12-01T09:00:00Z");
    // The first filing of the Sent copy fails; the list's copy arrives before the next.
    w.peers.imap.fault(Fault::new(
        "APPEND",
        Action::No("[OVERQUOTA] try later".into()),
    ));
    w.d.start().unwrap();
    let target = descriptor(find(&w.refresh(), "k1"));
    let (code, answer) = w.reply(&target, "I have five kilos.");
    assert_eq!(code, 0, "{answer}");
    eventually("the failed filing", || {
        w.peers.imap.log().count("APPEND") == 1
    });
    let before = w.refresh();
    let k1 = find(&before, "k1").clone();
    assert_eq!(mine(&k1), [false, true]);
    let back = list_copy(
        &submitted_id(&w),
        "Re: Seed swap Saturday",
        "I have five kilos.",
    )
    .in_reply_to("<g1@example.com>")
    .references("<g1@example.com>");
    w.deliver("INBOX", &back, &from_now(2));
    let unfiled = w.refresh();
    let read = find(&unfiled, "k1");
    assert_eq!(mine(read), [false, true], "{read:#}");
    assert_eq!(identities(read), identities(&k1));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    w.d.restart().unwrap();
    eventually("the Sent copy", || {
        w.peers
            .imap
            .folder("Sent")
            .is_some_and(|f| !f.messages.is_empty())
    });
    let filed = w.refresh();
    let read = find(&filed, "k1");
    assert_eq!(mine(read), [false, true], "{read:#}");
    assert_eq!(identities(read), identities(&k1));
    assert_eq!(read["updated_at"], k1["updated_at"]);
}
