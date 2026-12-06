//! The owner's own messages: a reply the owner sends from the phone is read
//! from Sent at the next refresh and reported as the owner's, from any of the
//! owner's identities (§FS-record.6.1, §FS-names.4.2), wherever the
//! configuration names them (§FS-names.4.2.1); one sent through Akoe is
//! reported the same way before its Sent copy is filed and after, so a
//! refresh never moves the row and ephor never reads it as changed
//! (§FS-interfaces.3.4, §FS-interfaces.3.4.1).

use std::time::{Duration, Instant};

use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{ImapConfig, Mail};
use serde_json::Value;

use super::world::{
    ALL_DELIVERED, OWNER, SUPPLIER, World, descriptor, find, from_now, messages_of, to_owner, words,
};

/// The owner with a second mail identity.
const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org", "owner@example.net"]
"#;

/// `akoe.toml` listing no `[identities]`: the owner's come from the accounts.
const UNLISTED: &str = r#"accounts = ["mail-me", "mail-biz"]
"#;

fn mine(c: &serde_json::Value) -> Vec<bool> {
    messages_of(c)
        .iter()
        .map(|m| m["mine"].as_bool().unwrap())
        .collect()
}

#[test]
fn a_reply_sent_from_the_phone_is_reported_as_the_owners() {
    // §FS-record.6.1: the next refresh reports the reply with mine: true.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    w.configure_main(MAIN, ALL_DELIVERED);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    w.d.start().unwrap();
    let before = w.refresh();
    assert_eq!(
        mine(find(&before, "k1")),
        [false],
        "the supplier wrote last"
    );
    let phone = |id: &str, from: &str, words: &str, refs: &str| {
        Mail::new()
            .id(id)
            .from(from)
            .to(SUPPLIER)
            .subject("Re: Crates")
            .in_reply_to(refs)
            .references(refs)
            .text(words)
    };
    let reply = phone(
        "<p1@example.org>",
        "owner@example.org",
        "Ten.",
        "<a1@supplier.example.org>",
    );
    w.deliver("Sent", &reply, "2026-12-01T10:00:00Z");
    let after = w.refresh();
    let k1 = find(&after, "k1");
    assert_eq!(words(k1), ["How many?", "Ten."]);
    assert_eq!(mine(k1), [false, true]);
    // From the owner's other identity, too.
    let more = phone(
        "<p2@example.net>",
        "owner@example.net",
        "Or twelve.",
        "<p1@example.org>",
    );
    w.deliver("Sent", &more, "2026-12-01T11:00:00Z");
    let k1 = w.refresh();
    let k1 = find(&k1, "k1");
    assert_eq!(mine(k1), [false, true, true]);
    assert_eq!(messages_of(k1)[2]["author"], "owner@example.net");
}

/// Waits up to ten seconds for `done`.
fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Each message as ephor recognises it: its author, `when` and words.
fn identities(c: &Value) -> Vec<(Value, Value, Value)> {
    messages_of(c)
        .iter()
        .map(|m| (m["author"].clone(), m["when"].clone(), m["text"].clone()))
        .collect()
}

#[test]
fn a_reply_through_akoe_reads_the_same_before_and_after_its_sent_copy_is_filed() {
    // §FS-interfaces.3.4: "a refresh never moves it"; §FS-interfaces.3.4.1: the same words.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    // The first filing of the Sent copy fails; the next pass is a minute away.
    w.peers.imap.fault(Fault::new(
        "APPEND",
        Action::No("[OVERQUOTA] try later".into()),
    ));
    w.d.start().unwrap();
    let target = descriptor(find(&w.refresh(), "k1"));
    let (code, answer) = w.reply(&target, "Ten crates.\nThe usual place.");
    assert_eq!(
        (code, &answer["status"]),
        (0, &Value::from("accepted")),
        "{answer}"
    );
    eventually("the failed filing", || {
        w.peers.imap.log().count("APPEND") == 1
    });
    let before = w.refresh();
    let k1 = find(&before, "k1").clone();
    assert!(
        w.peers
            .imap
            .folder("Sent")
            .is_none_or(|f| f.messages.is_empty()),
        "read before the Sent copy is filed"
    );
    assert_eq!(messages_of(&k1).len(), 2, "{k1:#}");
    assert_eq!(messages_of(&k1)[1]["mine"], true);
    // A restart's pass files it, a second later than its Date at least, and
    // the read shows the Sent copy instead.
    std::thread::sleep(Duration::from_millis(1100));
    w.d.restart().unwrap();
    eventually("the Sent copy", || {
        w.peers
            .imap
            .folder("Sent")
            .is_some_and(|f| !f.messages.is_empty())
    });
    let after = w.refresh();
    let filed = find(&after, "k1");
    assert_eq!(identities(filed), identities(&k1));
    assert_eq!(
        filed["updated_at"], k1["updated_at"],
        "a refresh never moves it"
    );
    assert_eq!(
        descriptor(filed),
        descriptor(&k1),
        "nothing new advanced it"
    );
}

#[test]
fn filing_akoes_reply_late_leaves_a_later_answer_last() {
    // §FS-interfaces.3.4: "Akoe's own message by its `Date`, whether or not a read has
    // shown it yet", so filing the copy after the supplier answered moves nothing.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    w.peers.imap.fault(Fault::new(
        "APPEND",
        Action::No("[OVERQUOTA] try later".into()),
    ));
    w.d.start().unwrap();
    let target = descriptor(find(&w.refresh(), "k1"));
    let (code, answer) = w.reply(&target, "Ten crates.");
    assert_eq!(
        (code, &answer["status"]),
        (0, &Value::from("accepted")),
        "{answer}"
    );
    eventually("the failed filing", || {
        w.peers.imap.log().count("APPEND") == 1
    });
    // The supplier answers after the reply's Date and before its copy is filed.
    let answer = Mail::new()
        .id("<a2@supplier.example.org>")
        .from(SUPPLIER)
        .to(OWNER)
        .subject("Re: Crates")
        .in_reply_to("<a1@supplier.example.org>")
        .references("<a1@supplier.example.org>")
        .text("And when?");
    w.deliver("INBOX", &answer, &from_now(1));
    let before = w.refresh();
    let k1 = find(&before, "k1").clone();
    assert_eq!(words(&k1), ["How many?", "Ten crates.", "And when?"]);
    assert_eq!(mine(&k1), [false, true, false], "the supplier wrote last");
    // The pass after a restart files the copy two seconds after the answer arrived.
    std::thread::sleep(Duration::from_millis(2100));
    w.d.restart().unwrap();
    eventually("the Sent copy", || {
        w.peers
            .imap
            .folder("Sent")
            .is_some_and(|f| !f.messages.is_empty())
    });
    let after = w.refresh();
    let filed = find(&after, "k1");
    assert_eq!(identities(filed), identities(&k1), "filing moved a message");
    assert_eq!(
        mine(filed),
        [false, true, false],
        "the supplier still wrote last"
    );
    assert_eq!(filed["updated_at"], k1["updated_at"]);
    // The next reply answers the supplier's, the newest message.
    let (code, answer) = w.reply(&descriptor(filed), "Tomorrow.");
    assert_eq!(
        (code, &answer["status"]),
        (0, &Value::from("accepted")),
        "{answer}"
    );
    let sent = w.peers.smtp.submissions();
    let data = String::from_utf8_lossy(&sent.last().unwrap().data);
    assert!(
        data.contains("In-Reply-To: <a2@supplier.example.org>"),
        "{data}"
    );
}

/// §FS-names.4.2.1: with no `[identities]`, mail-me's `[mail]` address, written in
/// capitals, and mail-biz's `identity` and address are all the owner's in mail-me's
/// threads, compared in lower case. mail-biz is declared and never paired, so it
/// reads nothing.
#[test]
fn the_owners_identities_are_every_accounts_own() {
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let me = w.account_file(ALL_DELIVERED).replace(
        "address = \"owner@example.org\"",
        "address = \"Owner@Example.org\"",
    );
    let biz = w
        .declared_file()
        .replace(
            "address = \"owner@example.org\"",
            "address = \"sourcing@example.com\"",
        )
        .replace(
            "network = \"mail\"\n",
            "network = \"mail\"\nidentity = \"owner@example.net\"\n",
        );
    w.d.write_config(UNLISTED, &[("mail-me", &me), ("mail-biz", &biz)])
        .unwrap();
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    w.d.start().unwrap();
    assert_eq!(mine(find(&w.refresh(), "k1")), [false]);
    let mut refs = String::from("<a1@supplier.example.org>");
    for (n, from) in [
        "OWNER@example.org",
        "Owner@EXAMPLE.net",
        "Sourcing@Example.com",
    ]
    .iter()
    .enumerate()
    {
        let id = format!("<p{n}@example.org>");
        let reply = Mail::new()
            .id(&id)
            .from(from)
            .to(SUPPLIER)
            .subject("Re: Crates")
            .in_reply_to(&refs)
            .references(&refs)
            .text("Ten.");
        w.deliver("Sent", &reply, &format!("2026-12-01T1{n}:00:00Z"));
        refs = id;
    }
    assert_eq!(mine(find(&w.refresh(), "k1")), [false, true, true, true]);
}
