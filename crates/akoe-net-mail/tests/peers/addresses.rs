//! The addresses a mail carries, from the newest message's headers to the SMTP
//! envelope: a reply leaves out a recipient no mail can go to, a quoted local
//! part is kept, every recipient the frozen headers name is an envelope
//! recipient, and a domain past ASCII is written in IDNA's form there
//! (§FS-sending.11.1, §AR-networks.4.1).

use akoe_model::diagnosis::Refusal;
use akoe_model::mail::MailHeaders;
use akoe_model::operation::OperationKind;
use akoe_model::payload::{Payload, SendPayload};
use akoe_model::scope::MailSelection;
use akoe_net::Sender;
use akoe_net::send::{Admitted, Attempt, Frozen, ReplyContext};
use akoe_net_fake::MemoryCache;
use akoe_testkit::{ImapConfig, Mail, SmtpConfig};

use crate::common::{World, observe, scope};
use crate::sender::reply;

/// Bo's answer, copied to a colleague by a quoted local part, to one by a
/// quoted local part inside angle brackets, to a local-only address as
/// internal mail carries, to a domain with an empty label, and to Cy.
fn bo_copied() -> Vec<u8> {
    Mail::new()
        .id("<b7@supplier.example.org>")
        .from("Bo <bo@supplier.example.org>")
        .to("owner@example.org")
        .cc("\"Sales\" <sales>, \"john doe\"@supplier.example.org, \
             bo@supplier..example.org, Cy <cy@example.org>, Dee <\"dee smith\"@supplier.example.org>")
        .subject("Order 7")
        .date("Tue, 10 Nov 2026 09:14:00 +0000")
        .text("Ready on Friday.")
        .build()
}

/// The headers of message `id` as a read indexed them.
async fn indexed(w: &World, id: &str) -> MailHeaders {
    let mut cache = MemoryCache::default();
    let s = scope(None, MailSelection::AllDelivered);
    observe(w, &s, &mut cache).await.unwrap();
    let row = cache
        .rows
        .into_iter()
        .find(|r| r.headers.message_id.as_ref().map(|m| m.as_str()) == Some(id));
    row.expect("the read indexed it").headers
}

fn with_headers(mut op: Admitted, h: MailHeaders) -> Admitted {
    op.context = Some(ReplyContext::Mail(h));
    op
}

/// A reply answers Bo and copies everyone else a mail can go to, the quoted
/// local parts kept; the local-only address and the empty-label domain are
/// left out rather than refuse the reply, as a mail client's Reply All
/// leaves them, and every recipient the frozen headers name is an envelope
/// recipient (§FS-sending.11.1, §AR-networks.4.1).
#[tokio::test]
async fn a_reply_leaves_out_an_address_no_mail_can_go_to() {
    let w = World::new().await;
    w.imap.deliver("INBOX", bo_copied(), "2026-11-10T09:14:03Z");
    let h = indexed(&w, "<b7@supplier.example.org>").await;
    let john = "\"john doe\"@supplier.example.org";
    assert!(h.cc.iter().any(|a| a == john), "{:?}", h.cc);
    let mut sender = w.adapter().sender;
    let f = sender.render(&with_headers(reply(7), h)).unwrap();
    let a = sender.attempt(&f).await;
    assert_eq!(a, Attempt::Accepted { network_id: None });
    let subs = w.smtp.submissions();
    assert_eq!(
        subs[0].rcpt_to,
        [
            "bo@supplier.example.org",
            john,
            "cy@example.org",
            "\"dee smith\"@supplier.example.org"
        ]
    );
}

/// Where the sender itself cannot be addressed there is no one to answer, so
/// the reply is refused and nothing is admitted (§FS-sending.11.1).
#[tokio::test]
async fn a_reply_whose_sender_cannot_be_addressed_is_refused() {
    let w = World::new().await;
    let mut op = reply(7);
    let Some(ReplyContext::Mail(h)) = &mut op.context else {
        unreachable!()
    };
    h.reply_to = vec!["sales".into()];
    assert_eq!(
        w.adapter().sender.render(&op).unwrap_err(),
        Refusal::Unrenderable("the sender's address does not parse".into())
    );
}

/// A recipient written with a quoted local part, which a header parser reads
/// back without it, is still an envelope recipient; a frozen recipient that
/// cannot be one rejects the attempt before `MAIL FROM`, so nothing is
/// accepted with a recipient left out (§AR-networks.4.1, §FS-sending.2).
#[tokio::test]
async fn every_recipient_the_frozen_headers_name_is_an_envelope_recipient() {
    let w = World::new().await;
    let mut op = reply(8);
    op.kind = OperationKind::Send;
    op.context = None;
    op.payload = Payload::Send(SendPayload {
        to: vec!["orders@supplier.example.org".into()],
        cc: vec!["\"bo smith\"@supplier.example.org".into()],
        subject: Some("Seed potatoes".into()),
        label: None,
        body: "Do you have 40 kg?".into(),
        reply_to: None,
    });
    let mut sender = w.adapter().sender;
    let f = sender.render(&op).unwrap();
    let a = sender.attempt(&f).await;
    assert_eq!(a, Attempt::Accepted { network_id: None });
    assert_eq!(
        w.smtp.submissions()[0].rcpt_to,
        [
            "orders@supplier.example.org",
            "\"bo smith\"@supplier.example.org"
        ]
    );
    let unaddressable = Frozen {
        bytes: b"From: owner@example.org\r\nTo: orders@supplier.example.org\r\n\
            Cc: bo@supplier..example.org\r\nSubject: x\r\n\r\nhi\r\n"
            .to_vec(),
        native_id: None,
    };
    let a = sender.attempt(&unaddressable).await;
    assert!(matches!(a, Attempt::Rejected { .. }), "{a:?}");
    assert_eq!(w.smtp.log().count("MAIL"), 1, "only the first attempt's");
    assert_eq!(w.smtp.submissions().len(), 1);
}

/// A reply from `owner@müller.example.org` to a supplier at
/// `bücher.example.org`, copied to `cc`.
fn idn_reply(cc: &[&str]) -> Admitted {
    let mut op = reply(7);
    op.from = "owner@müller.example.org".parse().unwrap();
    op.owner = vec![op.from.clone()];
    if let Some(ReplyContext::Mail(h)) = &mut op.context {
        h.from = vec!["orders@bücher.example.org".into()];
        h.to = vec!["owner@müller.example.org".into()];
        h.cc = cc.iter().map(|a| (*a).to_owned()).collect();
    }
    op
}

/// An account and a supplier whose domains are past ASCII: the envelope
/// writes each domain in IDNA's form, so a server holding to RFC 6531 takes
/// it with no `SMTPUTF8`. A local part past ASCII declares `SMTPUTF8` where
/// the server offers it, and is rejected before `MAIL FROM` where it does
/// not (§AR-networks.4.1).
#[tokio::test]
async fn a_domain_past_ascii_goes_into_the_envelope_in_idna_form() {
    let w = World::new().await;
    let mut sender = w.adapter().sender;
    let f = sender.render(&idn_reply(&[])).unwrap();
    let a = sender.attempt(&f).await;
    assert_eq!(a, Attempt::Accepted { network_id: None });
    let subs = w.smtp.submissions();
    assert_eq!(subs[0].mail_from, "owner@xn--mller-kva.example.org");
    assert_eq!(subs[0].rcpt_to, ["orders@xn--bcher-kva.example.org"]);
    assert!(w.smtp.log().lines().iter().all(|l| !l.contains("SMTPUTF8")));

    let f = sender.render(&idn_reply(&["björn@example.org"])).unwrap();
    let a = sender.attempt(&f).await;
    assert_eq!(a, Attempt::Accepted { network_id: None });
    let mail = w.smtp.log().starting("MAIL FROM");
    assert!(mail[1].ends_with(" SMTPUTF8"), "{mail:?}");
    assert_eq!(w.smtp.submissions()[1].rcpt_to[1], "björn@example.org");

    let plain = SmtpConfig {
        smtputf8: false,
        ..SmtpConfig::default()
    };
    let old = World::with(ImapConfig::default(), plain).await;
    let a = old.adapter().sender.attempt(&f).await;
    let why = "the SMTP server offers no SMTPUTF8 for an address past ASCII";
    assert_eq!(a, Attempt::Rejected { why: why.into() });
    assert_eq!(old.smtp.log().count("MAIL"), 0);
}
