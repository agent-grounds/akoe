//! Mail from a sender on an internationalized domain, who may write a
//! `Message-ID` past 7-bit: a reply through Akoe names that id as it was
//! written, so it is threaded at the recipient and stays in its conversation,
//! read back from Sent and answered; a submission server that offers no
//! `SMTPUTF8` rejects it, nothing sent (§FS-sending.11, §FS-sending.11.1).

use akoe_testkit::{Mail, SmtpConfig};
use serde_json::{Value, json};

use super::own::eventually;
use super::world::{OWNER, World, descriptor, find, from_now, ids, words};

/// Ana, on an internationalized domain.
const ANA: &str = "ana@m\u{fc}nchen.example.org";

/// Ana's question, whose only id is past 7-bit.
fn question() -> Mail {
    Mail::new()
        .id("<1@m\u{fc}nchen.example.org>")
        .from(ANA)
        .to(OWNER)
        .subject("Crates")
        .date("Tue, 01 Dec 2026 09:00:00 +0000")
        .text("How many crates?")
}

/// The `Message-ID` a submitted message carries.
fn message_id(data: &str) -> String {
    let line = data.lines().find_map(|l| l.strip_prefix("Message-ID: "));
    line.expect("a Message-ID").trim().to_owned()
}

#[test]
fn a_reply_to_a_thread_whose_only_id_is_eight_bit_names_it_and_stays_in_its_conversation() {
    // §FS-sending.11: the reply carries `In-Reply-To` and `References` that put it in the
    // same conversation; §FS-sending.11.1: an 8-bit id is named as it was written.
    let w = World::started();
    w.deliver("INBOX", &question(), "2026-12-01T09:00:00Z");
    let target = descriptor(find(&w.refresh(), "k1"));
    let (code, answer) = w.reply(&target, "Ten crates.");
    assert_eq!(
        (code, &answer["status"]),
        (0, &Value::from("accepted")),
        "{answer}"
    );
    let submitted = &w.peers.smtp.submissions()[0];
    let sent = String::from_utf8(submitted.data.clone()).expect("UTF-8, never an encoded word");
    for header in ["In-Reply-To", "References"] {
        let named = format!("\r\n{header}: <1@m\u{fc}nchen.example.org>\r\n");
        assert!(sent.contains(&named), "{header} names Ana's id: {sent}");
    }
    let mail_from = w.peers.smtp.log().starting("MAIL FROM");
    assert!(mail_from[0].ends_with(" SMTPUTF8"), "{mail_from:?}");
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

#[test]
fn a_reply_naming_an_eight_bit_id_is_rejected_by_a_server_without_smtputf8() {
    // §FS-sending.11.1: such a reply needs `SMTPUTF8`; where the owner's submission server
    // offers none, it is rejected before any of it is sent.
    let w = World::started_with(SmtpConfig {
        smtputf8: false,
        ..SmtpConfig::default()
    });
    w.deliver("INBOX", &question(), "2026-12-01T09:00:00Z");
    let target = descriptor(find(&w.refresh(), "k1"));
    let note = "mail-me: operation 1 was rejected by the network: the SMTP server offers no \
                SMTPUTF8 for a message id past ASCII; nothing sent";
    assert_eq!(
        w.reply(&target, "Ten crates."),
        (0, json!({"status": "refused", "note": note}))
    );
    assert_eq!(w.peers.smtp.log().count("MAIL"), 0);
    assert!(w.peers.smtp.submissions().is_empty());
}

#[test]
fn a_reply_to_a_seven_bit_mail_in_a_thread_begun_under_an_eight_bit_id_needs_no_smtputf8() {
    // §FS-sending.11.1: only a newest message whose `Message-ID` is past 7-bit makes the
    // reply need `SMTPUTF8`; Bo's answer to Ana's question is 7-bit, so the reply to it goes
    // out through a server without it, threaded under Bo's id (§FS-sending.11).
    let w = World::started_with(SmtpConfig {
        smtputf8: false,
        ..SmtpConfig::default()
    });
    w.deliver("INBOX", &question(), "2026-12-01T09:00:00Z");
    let bo = Mail::new()
        .id("<b2@example.org>")
        .from("bo@example.org")
        .to(OWNER)
        .subject("Re: Crates")
        .date("Tue, 01 Dec 2026 10:00:00 +0000")
        .in_reply_to("<1@m\u{fc}nchen.example.org>")
        .references("<1@m\u{fc}nchen.example.org>")
        .text("Ten from me.");
    w.deliver("INBOX", &bo, "2026-12-01T10:00:00Z");
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    assert_eq!(words(k1), ["How many crates?", "Ten from me."]);
    let (code, answer) = w.reply(&descriptor(k1), "Twenty, then.");
    assert_eq!(
        (code, &answer["status"]),
        (0, &Value::from("accepted")),
        "{answer}"
    );
    let submitted = &w.peers.smtp.submissions()[0];
    let sent = String::from_utf8_lossy(&submitted.data);
    for header in ["In-Reply-To", "References"] {
        let named = format!("\r\n{header}: <b2@example.org>\r\n");
        assert!(
            sent.contains(&named),
            "{header} names Bo's id alone: {sent}"
        );
    }
    let mail_from = w.peers.smtp.log().starting("MAIL FROM");
    assert!(!mail_from[0].contains("SMTPUTF8"), "{mail_from:?}");
}
