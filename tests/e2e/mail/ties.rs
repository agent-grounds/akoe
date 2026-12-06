//! Ties in a mail thread's order: messages its server received in the same
//! second go in the order of their native ids, Akoe's own mail by its `Date`
//! and its `Message-ID` alike before its Sent copy is read and after, so
//! filing that copy reorders nothing (§FS-interfaces.3.4).

use std::time::Duration;

use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{ImapConfig, Mail};
use serde_json::Value;

use super::own::{eventually, identities};
use super::world::{
    ALL_DELIVERED, OWNER, SUPPLIER, World, descriptor, find, messages_of, to_owner, words,
};

#[test]
fn akoes_reply_and_an_answer_received_in_its_second_keep_their_order_once_it_is_filed() {
    // §FS-interfaces.3.4: a thread is ordered "ties in the order of their native ids", and
    // Akoe's own mail "whether or not a read has shown it yet", so filing it moves nothing.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    w.peers.imap.fault(Fault::new(
        "APPEND",
        Action::No("[OVERQUOTA] try later".into()),
    ));
    w.d.start().unwrap();
    let target = descriptor(find(&w.refresh(), "k1"));
    let (code, accepted) = w.reply(&target, "Ten crates.");
    assert_eq!(
        (code, &accepted["status"]),
        (0, &Value::from("accepted")),
        "{accepted}"
    );
    eventually("the failed filing", || {
        w.peers.imap.log().count("APPEND") == 1
    });
    let own = find(&w.refresh(), "k1").clone();
    let date = messages_of(&own)[1]["when"].as_str().unwrap().to_owned();
    // The supplier's answer reaches the server in the second Akoe's reply is dated, and
    // its id sorts after Akoe's own `<akoe.…>`.
    let answer = Mail::new()
        .id("<b2@supplier.example.org>")
        .from(SUPPLIER)
        .to(OWNER)
        .subject("Re: Crates")
        .in_reply_to("<a1@supplier.example.org>")
        .references("<a1@supplier.example.org>")
        .text("And when?");
    w.deliver("INBOX", &answer, &date);
    let before = find(&w.refresh(), "k1").clone();
    assert_eq!(
        words(&before),
        ["How many?", "Ten crates.", "And when?"],
        "ties go by native id"
    );
    std::thread::sleep(Duration::from_millis(1100));
    w.d.restart().unwrap();
    eventually("the Sent copy", || {
        w.peers
            .imap
            .folder("Sent")
            .is_some_and(|f| !f.messages.is_empty())
    });
    let after = find(&w.refresh(), "k1").clone();
    assert_eq!(
        identities(&after),
        identities(&before),
        "filing moved a message"
    );
    assert_eq!(after["updated_at"], before["updated_at"]);
}
