//! The mail sender against the scripted peers: the frozen bytes, and the one
//! SMTP attempt and its classification (§AR-networks.4, §AR-networks.2,
//! §FS-sending.2, §FS-sending.11). Its follow-ups on IMAP are
//! [`crate::follow_up`]'s.

use std::time::Duration;

use akoe_model::diagnosis::Refusal;
use akoe_model::mail::MailHeaders;
use akoe_model::operation::OperationKind;
use akoe_model::payload::{Payload, SendPayload};
use akoe_model::{OperationNumber, PersonId};
use akoe_net::Sender;
use akoe_net::send::{Admitted, Attempt, Frozen, ReplyContext};
use akoe_testkit::smtp::{Reaction, SmtpFault, Step};
use mail_parser::MessageParser;

use crate::common::{OWNER, World};

fn owner() -> PersonId {
    OWNER.parse().unwrap()
}

/// §FS-sending.11's example: the supplier's newest message, to the owner
/// and sales@.
fn supplier_headers() -> MailHeaders {
    MailHeaders {
        message_id: Some("<o12@supplier.example.org>".parse().unwrap()),
        references: vec![],
        in_reply_to: vec![],
        subject: Some("Order 12".into()),
        from: vec!["orders@supplier.example.org".into()],
        reply_to: vec![],
        to: vec![OWNER.into(), "sales@supplier.example.org".into()],
        cc: vec![],
    }
}

pub(crate) fn reply(number: u64) -> Admitted {
    Admitted {
        number: OperationNumber(number),
        kind: OperationKind::Reply,
        payload: Payload::Reply {
            text: "Thanks, confirmed.".into(),
        },
        from: owner(),
        owner: vec![owner()],
        context: Some(ReplyContext::Mail(supplier_headers())),
    }
}

pub(crate) fn frozen(w: &World, number: u64) -> Frozen {
    w.adapter().sender.render(&reply(number)).unwrap()
}

/// A reply goes Reply All with `Re: ` once and the threading headers; Akoe
/// sets `From`, `Date` and `Message-ID`, and the frozen id is the header's
/// (§FS-sending.11, §FS-names.2).
#[tokio::test]
async fn a_reply_is_rendered_as_reply_all_with_its_message_id() {
    let w = World::new().await;
    let f = frozen(&w, 7);
    let m = MessageParser::default().parse(&f.bytes).unwrap();
    let id = f.native_id.clone().unwrap();
    assert!(id.as_str().starts_with("<akoe.7."), "{id}");
    assert!(id.as_str().ends_with("@example.org>"));
    assert_eq!(format!("<{}>", m.message_id().unwrap()), id.as_str());
    assert_eq!(m.subject(), Some("Re: Order 12"));
    let addrs = |a: Option<&mail_parser::Address<'_>>| -> Vec<String> {
        a.map(|a| {
            a.iter()
                .filter_map(|x| x.address())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
    };
    assert_eq!(addrs(m.from()), [OWNER]);
    assert_eq!(addrs(m.to()), ["orders@supplier.example.org"]);
    assert_eq!(addrs(m.cc()), ["sales@supplier.example.org"]);
    assert_eq!(m.in_reply_to().as_text(), Some("o12@supplier.example.org"));
    assert!(m.date().is_some());
    assert_eq!(m.body_text(0).unwrap().trim(), "Thanks, confirmed.");
}

/// A reply to a mail whose `Message-ID` is 8-bit, as a sender on an SMTPUTF8
/// domain writes it, leaves that id out of `In-Reply-To` and `References`, as
/// it leaves a digest out: written there it would go out as an RFC 2047
/// encoded word, which no reader takes for an id, and the parent would be lost
/// from the chain. The 7-bit ids stay, and the bytes stay 7-bit
/// (§AR-networks.4.1, §FS-sending.11).
#[tokio::test]
async fn a_reply_to_an_eight_bit_id_leaves_it_out_of_the_threading_headers() {
    let w = World::new().await;
    let mut op = reply(11);
    let Some(ReplyContext::Mail(h)) = &mut op.context else {
        unreachable!()
    };
    h.message_id = Some("<1@m\u{fc}nchen.example.org>".parse().unwrap());
    h.references = vec![
        "<0@example.org>".parse().unwrap(),
        "<\u{fffd}t\u{fffd}@spam.example.org>".parse().unwrap(),
    ];
    let f = w.adapter().sender.render(&op).unwrap();
    let head = String::from_utf8_lossy(&f.bytes);
    assert!(f.bytes.is_ascii() && !head.contains("=?"), "{head}");
    let m = MessageParser::default().parse(&f.bytes).unwrap();
    assert!(m.in_reply_to().is_empty(), "{:?}", m.in_reply_to());
    assert_eq!(m.references().as_text(), Some("0@example.org"));
}

/// A new mail goes where `--to` and `--cc` say; one with no recipient, or
/// a reply with no headers to answer, is refused before any byte is sent.
#[tokio::test]
async fn a_new_mail_takes_its_recipients_and_a_bad_one_is_refused() {
    let w = World::new().await;
    let sender = w.adapter().sender;
    let mut op = reply(8);
    op.kind = OperationKind::Send;
    op.context = None;
    op.payload = Payload::Send(SendPayload {
        to: vec!["orders@supplier.example.org".into()],
        cc: vec![],
        subject: Some("Seed potatoes".into()),
        label: Some("suppliers".into()),
        body: "Do you have 40 kg?".into(),
        reply_to: None,
    });
    let f = sender.render(&op).unwrap();
    let m = MessageParser::default().parse(&f.bytes).unwrap();
    assert_eq!(m.subject(), Some("Seed potatoes"));
    assert!(m.in_reply_to().is_empty());
    let Payload::Send(p) = &mut op.payload else {
        unreachable!()
    };
    p.to = vec!["not an address".into()];
    assert!(sender.render(&op).is_err());
    let mut bare = reply(9);
    bare.context = None;
    assert!(sender.render(&bare).is_err());
}

/// A label is written into an IMAP command line on Gmail, which a line break
/// would end; one holding a control character is refused at rendering, and so
/// is an empty one, which names no room, so nothing is admitted
/// (§AR-networks.4.1, §AR-ledger.2 step 8).
#[tokio::test]
async fn a_label_holding_a_control_character_or_none_is_refused_at_rendering() {
    let w = World::new().await;
    let sender = w.adapter().sender;
    let control = "the label holds a control character";
    for (label, why) in [
        ("Leads\r\nA1 UID MOVE 1:* Trash\r\nX", control),
        ("Leads\n", control),
        ("Le\0ads", control),
        ("", "the label is empty"),
    ] {
        let mut op = reply(10);
        op.kind = OperationKind::Send;
        op.context = None;
        op.payload = Payload::Send(SendPayload {
            to: vec!["orders@supplier.example.org".into()],
            cc: vec![],
            subject: Some("Seed potatoes".into()),
            label: Some(label.into()),
            body: "Do you have 40 kg?".into(),
            reply_to: None,
        });
        assert_eq!(
            sender.render(&op).unwrap_err(),
            Refusal::Unrenderable(why.into()),
            "{label:?}"
        );
    }
}

/// One attempt, one connection: the server's 250 to the final dot is
/// `Accepted`, and exactly the frozen bytes went (§AR-networks.2).
#[tokio::test]
async fn an_accepted_attempt_submits_the_frozen_bytes_once() {
    let w = World::new().await;
    let f = frozen(&w, 7);
    let a = w.adapter().sender.attempt(&f).await;
    assert_eq!(a, Attempt::Accepted { network_id: None });
    let subs = w.smtp.submissions();
    assert_eq!(subs.len(), 1);
    assert!(subs[0].accepted);
    assert_eq!(subs[0].mail_from, OWNER);
    assert_eq!(
        subs[0].rcpt_to,
        ["orders@supplier.example.org", "sales@supplier.example.org"]
    );
    let sent = String::from_utf8_lossy(&subs[0].data);
    assert!(sent.contains(&format!("Message-ID: {}", f.native_id.unwrap())));
    assert_eq!(w.smtp.connections(), 1);
    assert_eq!(w.smtp.log().count("AUTH PLAIN ***"), 1);
}

/// Refused before DATA is `Rejected` and nothing was sent; a negative reply
/// to the final dot is `Rejected` too (§FS-sending.2).
#[tokio::test]
async fn a_refusal_before_data_or_at_the_dot_is_rejected() {
    let w = World::new().await;
    let f = frozen(&w, 7);
    w.smtp.fault(SmtpFault::new(
        Step::Rcpt,
        Reaction::Reply(550, "no such user".into()),
    ));
    let a = w.adapter().sender.attempt(&f).await;
    assert!(matches!(a, Attempt::Rejected { .. }), "{a:?}");
    assert!(w.smtp.submissions().is_empty());
    assert_eq!(w.smtp.log().count("DATA"), 0);
    w.smtp.fault(SmtpFault::new(
        Step::Message,
        Reaction::Reply(554, "rejected as spam".into()),
    ));
    let a = w.adapter().sender.attempt(&f).await;
    assert!(matches!(a, Attempt::Rejected { .. }), "{a:?}");
    assert_eq!(
        w.smtp.connections(),
        2,
        "one connection per attempt, no retry"
    );
}

/// A connection cut after the final dot is `Unknown`: the server may have
/// queued it, and the adapter never tries again (§AR-networks.2).
#[tokio::test]
async fn a_connection_cut_after_the_final_dot_is_unknown() {
    let w = World::new().await;
    let f = frozen(&w, 7);
    w.smtp.fault(SmtpFault::new(Step::Message, Reaction::Drop));
    let a = w.adapter().sender.attempt(&f).await;
    assert!(matches!(a, Attempt::Unknown { .. }), "{a:?}");
    let subs = w.smtp.submissions();
    assert_eq!((subs.len(), subs[0].accepted), (1, false));
    assert_eq!(w.smtp.connections(), 1);
}

/// No reply to the final dot within the timeout is `Unknown` as well.
#[tokio::test]
async fn no_reply_to_the_final_dot_is_unknown() {
    let w = World::new().await;
    w.smtp.fault(SmtpFault::new(Step::Message, Reaction::Hang));
    let mut settings = w.settings();
    settings.timeout = Duration::from_millis(400);
    let mut sender = akoe_net_mail::MailAdapter::new(settings).sender;
    let f = sender.render(&reply(7)).unwrap();
    let a = sender.attempt(&f).await;
    assert!(matches!(a, Attempt::Unknown { .. }), "{a:?}");
}

/// A plain SMTP peer that offers no `STARTTLS`, as a stripping middlebox or
/// a tarpit does, and never answers `QUIT`; answers its port.
async fn tarpit() -> u16 {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let Ok((tcp, _)) = listener.accept().await else {
            return;
        };
        let (read, mut write) = tcp.into_split();
        let mut lines = BufReader::new(read).lines();
        let _ = write.write_all(b"220 peer.example.org ESMTP\r\n").await;
        while let Ok(Some(line)) = lines.next_line().await {
            if line.to_ascii_uppercase().starts_with("EHLO") {
                let _ = write
                    .write_all(b"250-peer.example.org\r\n250 SIZE 1000000\r\n")
                    .await;
            }
            // QUIT, and anything else, is never answered.
        }
    });
    port
}

/// A STARTTLS account whose server offers none is `Rejected` within the
/// step's timeout, even when the server never answers the `QUIT` that ends
/// the session: sending it is a network step like any other (§AR-networks.4.1).
#[tokio::test]
async fn a_server_offering_no_starttls_is_rejected_though_it_never_answers_quit() {
    let w = World::new().await;
    let f = frozen(&w, 7);
    let mut settings = w.settings();
    settings.smtp.port = tarpit().await;
    settings.smtp.security = akoe_net_mail::Security::StartTls;
    settings.timeout = Duration::from_millis(300);
    let mut sender = akoe_net_mail::MailAdapter::new(settings).sender;
    let a = tokio::time::timeout(Duration::from_secs(5), sender.attempt(&f))
        .await
        .expect("the attempt ends within its steps' timeouts");
    assert_eq!(
        a,
        Attempt::Rejected {
            why: "the SMTP server offers no STARTTLS".into()
        }
    );
}
