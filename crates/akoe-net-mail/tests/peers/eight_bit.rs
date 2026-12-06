//! A mail reply in a thread whose ids are past 7-bit, as a sender on an
//! internationalized domain writes them: the frozen bytes name such an id as
//! it was written, and the attempt needs `SMTPUTF8` only where the newest
//! message's own id is one (§AR-networks.4.1).

use akoe_net::Sender;
use akoe_net::send::{Attempt, ReplyContext};
use akoe_testkit::{ImapConfig, SmtpConfig};
use mail_parser::MessageParser;

use crate::common::{OWNER, World};
use crate::sender::reply;

/// A reply to a mail whose `Message-ID` is 8-bit, as a sender on an SMTPUTF8
/// domain writes it, names that id in `In-Reply-To` and `References` as it was
/// written, in UTF-8, as RFC 6532 lets a message carry it, never as an RFC
/// 2047 encoded word, which no reader takes for an id. An id read with U+FFFD
/// for bytes that were not UTF-8 is not the one its sender wrote, and is left
/// out as a digest is, so a thread holding only such an id leaves the bytes
/// 7-bit (§AR-networks.4.1).
#[tokio::test]
async fn a_reply_to_an_eight_bit_id_names_it_raw_in_the_threading_headers() {
    let w = World::new().await;
    let sender = w.adapter().sender;
    let mut op = reply(11);
    let Some(ReplyContext::Mail(h)) = &mut op.context else {
        unreachable!()
    };
    h.message_id = Some("<1@m\u{fc}nchen.example.org>".parse().unwrap());
    h.references = vec![
        "<0@example.org>".parse().unwrap(),
        "<\u{fffd}t\u{fffd}@spam.example.org>".parse().unwrap(),
    ];
    let f = sender.render(&op).unwrap();
    let head = String::from_utf8(f.bytes.clone()).unwrap();
    assert!(!head.contains("=?"), "{head}");
    let m = MessageParser::default().parse(&f.bytes).unwrap();
    assert_eq!(
        m.in_reply_to().as_text(),
        Some("1@m\u{fc}nchen.example.org")
    );
    let refs = m.references().as_text_list().unwrap_or_default();
    assert_eq!(refs, ["0@example.org", "1@m\u{fc}nchen.example.org"]);

    let Some(ReplyContext::Mail(h)) = &mut op.context else {
        unreachable!()
    };
    h.message_id = Some("<2@example.org>".parse().unwrap());
    let f = sender.render(&op).unwrap();
    assert!(f.bytes.is_ascii(), "{}", String::from_utf8_lossy(&f.bytes));
    let m = MessageParser::default().parse(&f.bytes).unwrap();
    let refs = m.references().as_text_list().unwrap_or_default();
    assert_eq!(refs, ["0@example.org", "2@example.org"]);
}

/// A reply naming an id past ASCII has no 7-bit form, as an address's local
/// part past ASCII has none: its attempt declares `SMTPUTF8` where the server
/// offers it, and is rejected before `MAIL FROM` where it does not, nothing
/// sent (§AR-networks.4.1).
#[tokio::test]
async fn a_reply_naming_an_eight_bit_id_declares_smtputf8_or_is_rejected() {
    let mut op = reply(12);
    let Some(ReplyContext::Mail(h)) = &mut op.context else {
        unreachable!()
    };
    h.message_id = Some("<1@m\u{fc}nchen.example.org>".parse().unwrap());
    let w = World::new().await;
    let mut sender = w.adapter().sender;
    let f = sender.render(&op).unwrap();
    assert_eq!(
        sender.attempt(&f).await,
        Attempt::Accepted { network_id: None }
    );
    let mail = w.smtp.log().starting("MAIL FROM");
    assert!(mail[0].ends_with(" SMTPUTF8"), "{mail:?}");

    let plain = SmtpConfig {
        smtputf8: false,
        ..SmtpConfig::default()
    };
    let old = World::with(ImapConfig::default(), plain).await;
    let why = "the SMTP server offers no SMTPUTF8 for a message id past ASCII";
    assert_eq!(
        old.adapter().sender.attempt(&f).await,
        Attempt::Rejected { why: why.into() }
    );
    assert_eq!(old.smtp.log().count("MAIL"), 0);
    assert!(old.smtp.submissions().is_empty());
}

/// A reply to Bo's 7-bit mail, which answers Ana's question under an 8-bit
/// id, names only Bo's in `References`: an older id past 7-bit is named only
/// where the newest message's own is too, so the reply stays 7-bit and a
/// server without `SMTPUTF8` sends it, threaded under Bo's (§AR-networks.4.1).
#[tokio::test]
async fn a_reply_to_a_seven_bit_id_under_an_eight_bit_root_needs_no_smtputf8() {
    let mut op = reply(21);
    let Some(ReplyContext::Mail(h)) = &mut op.context else {
        unreachable!()
    };
    h.message_id = Some("<b2@example.org>".parse().unwrap());
    h.from = vec!["bo@example.org".into()];
    h.to = vec![OWNER.into()];
    h.references = vec!["<1@m\u{fc}nchen.example.org>".parse().unwrap()];
    h.in_reply_to = h.references.clone();
    let plain = SmtpConfig {
        smtputf8: false,
        ..SmtpConfig::default()
    };
    let w = World::with(ImapConfig::default(), plain).await;
    let mut sender = w.adapter().sender;
    let f = sender.render(&op).unwrap();
    assert!(f.bytes.is_ascii(), "{}", String::from_utf8_lossy(&f.bytes));
    let m = MessageParser::default().parse(&f.bytes).unwrap();
    assert_eq!(m.in_reply_to().as_text(), Some("b2@example.org"));
    let refs = m.references().as_text_list().unwrap_or_default();
    assert_eq!(refs, ["b2@example.org"]);
    assert_eq!(
        sender.attempt(&f).await,
        Attempt::Accepted { network_id: None }
    );
    let mail = w.smtp.log().starting("MAIL FROM");
    assert!(!mail[0].contains("SMTPUTF8"), "{mail:?}");
}
