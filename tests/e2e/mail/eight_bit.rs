//! Mail from a sender on an internationalized domain, who may write a
//! `Message-ID` past 7-bit: a reply through Akoe cannot name that id, and
//! still stays in its conversation, read back from Sent and answered
//! (§FS-sending.11.1).

use akoe_testkit::Mail;
use serde_json::Value;

use super::own::eventually;
use super::world::{OWNER, World, descriptor, find, from_now, ids, words};

/// Ana, on an internationalized domain.
const ANA: &str = "ana@m\u{fc}nchen.example.org";

/// The `Message-ID` a submitted message carries.
fn message_id(data: &str) -> String {
    let line = data.lines().find_map(|l| l.strip_prefix("Message-ID: "));
    line.expect("a Message-ID").trim().to_owned()
}

#[test]
fn a_reply_to_a_thread_whose_only_id_is_eight_bit_stays_in_its_conversation() {
    // §FS-sending.11.1: an 8-bit `Message-ID` "is not named in the reply's `In-Reply-To` or
    // `References`"; the reply, and Ana's answer to it, stay in the conversation.
    let w = World::started();
    let question = Mail::new()
        .id("<1@m\u{fc}nchen.example.org>")
        .from(ANA)
        .to(OWNER)
        .subject("Crates")
        .date("Tue, 01 Dec 2026 09:00:00 +0000")
        .text("How many crates?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    let target = descriptor(find(&w.refresh(), "k1"));
    let (code, answer) = w.reply(&target, "Ten crates.");
    assert_eq!(
        (code, &answer["status"]),
        (0, &Value::from("accepted")),
        "{answer}"
    );
    let sent = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
    assert!(
        !sent.contains("In-Reply-To:") && !sent.contains("References:"),
        "no 7-bit id is left to name: {sent}"
    );
    eventually("the Sent copy", || {
        w.peers
            .imap
            .folder("Sent")
            .is_some_and(|f| !f.messages.is_empty())
    });
    let filed = w.refresh();
    assert_eq!(ids(&filed), ["k1"], "{filed:#?}");
    assert_eq!(
        words(find(&filed, "k1")),
        ["How many crates?", "Ten crates."]
    );
    // Ana answers Akoe's reply, naming only its id.
    let own = message_id(&sent);
    let fine = Mail::new()
        .id("<2@m\u{fc}nchen.example.org>")
        .from(ANA)
        .to(OWNER)
        .subject("Re: Crates")
        .in_reply_to(&own)
        .references(&own)
        .text("Fine.");
    w.deliver("INBOX", &fine, &from_now(1));
    let last = w.refresh();
    assert_eq!(ids(&last), ["k1"], "{last:#?}");
    assert_eq!(
        words(find(&last, "k1")),
        ["How many crates?", "Ten crates.", "Fine."]
    );
}
