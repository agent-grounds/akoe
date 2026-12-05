//! Conformance: akoe-net's shared kit over the scripted peers, and what is
//! mail's alone: the adapter's facts, TLS on every connection with no
//! credential sent before the certificate verifies, and an observation that
//! changes nothing (§AR-networks.2, §AR-networks.4, §FS-privacy.1,
//! §AR-testing.3).

use akoe_model::Network;
use akoe_model::scope::MailSelection;
use akoe_net::{Adapter, Sender};
use akoe_net_mail::{Security, Trust};
use akoe_testkit::{ImapConfig, Mail, SmtpConfig, TestCa};

use akoe_net::conformance::{self, Check, Verdict};

use crate::common::{World, changes, observe_fresh, scope};
use crate::kit::MailPeer;

/// Every check of the shared kit holds for mail, or does not apply to a
/// reader: the lease and acknowledgement checks are a keeper's, and mail has
/// no native mentions (§AR-testing.3).
#[tokio::test]
async fn the_shared_conformance_kit_holds() {
    let mut peer = MailPeer::new().await;
    let report = conformance::run(&mut peer).await;
    assert!(report.ok(), "{report}");
    for check in [
        Check::CommitBeforeAck,
        Check::LeaseFromSession,
        Check::OtherMentionSelectsNothing,
    ] {
        assert!(
            matches!(report.verdict(check), Some(Verdict::Skipped(_))),
            "{check:?}: {report}"
        );
    }
    assert_eq!(report.passed.len(), 6, "{report}");
}

/// The mail adapter reads, sends and settles, keeps no words, and reports no
/// edits (§AR-networks.2).
#[tokio::test]
async fn the_facts_are_the_mail_facts() {
    let w = World::new().await;
    let a = w.adapter();
    let facts = a.reader.facts();
    assert_eq!(facts.network, Network::Mail);
    assert!(facts.can_send && facts.can_settle && facts.observes_attachments);
    let set = a.into_set();
    assert!(set.reader.is_some() && set.sender.is_some() && set.settler.is_some());
    assert!(set.keeper.is_none());
}

/// A certificate from another CA is refused before any credential: the IMAP
/// peer never sees `LOGIN`, the SMTP peer never sees `AUTH` (§FS-privacy.1).
#[tokio::test]
async fn an_unverified_certificate_is_refused_before_any_credential() {
    let w = World::new().await;
    w.imap.deliver(
        "INBOX",
        Mail::new().id("<x@example.org>").text("x").build(),
        "2026-11-10T09:00:00Z",
    );
    let mut settings = w.settings();
    settings.trust = Trust::Roots(vec![TestCa::new().root_der()]);
    let mut adapter = akoe_net_mail::MailAdapter::new(settings);
    let s = scope(Some("2026-11-05"), MailSelection::Filtered);
    let e = akoe_net::Reader::observe(
        &mut adapter.reader,
        &s,
        &mut akoe_net_fake::MemoryCache::default(),
    )
    .await
    .unwrap_err();
    assert!(e.to_string().contains("verified TLS"), "{e}");
    assert!(w.log().lines().is_empty());
    let f = w.adapter().sender.render(&crate_reply()).unwrap();
    let a = adapter.sender.attempt(&f).await;
    assert!(matches!(a, akoe_net::Attempt::Rejected { .. }), "{a:?}");
    assert_eq!(w.smtp.log().count("AUTH"), 0);
}

/// `STARTTLS` upgrades and verifies before the login; a server that does
/// not offer it is refused before any credential (§FS-privacy.1).
#[tokio::test]
async fn starttls_is_required_before_the_login() {
    let tls = World::with(
        ImapConfig {
            security: akoe_testkit::Security::StartTls,
            ..Default::default()
        },
        SmtpConfig {
            security: akoe_testkit::Security::StartTls,
            ..Default::default()
        },
    )
    .await;
    let mut settings = tls.settings();
    settings.imap.security = Security::StartTls;
    settings.smtp.security = Security::StartTls;
    let mut adapter = akoe_net_mail::MailAdapter::new(settings);
    let s = scope(Some("2026-11-05"), MailSelection::Filtered);
    akoe_net::Reader::observe(
        &mut adapter.reader,
        &s,
        &mut akoe_net_fake::MemoryCache::default(),
    )
    .await
    .unwrap();
    let log = tls.log().lines();
    assert_eq!(log[..2], ["STARTTLS".to_owned(), "LOGIN ***".to_owned()]);
    let f = adapter.sender.render(&crate_reply()).unwrap();
    let a = adapter.sender.attempt(&f).await;
    assert_eq!(a, akoe_net::Attempt::Accepted { network_id: None });

    let plain = World::with(
        ImapConfig {
            security: akoe_testkit::Security::Plain,
            ..Default::default()
        },
        SmtpConfig {
            security: akoe_testkit::Security::Plain,
            ..Default::default()
        },
    )
    .await;
    let mut settings = plain.settings();
    settings.imap.security = Security::StartTls;
    settings.smtp.security = Security::StartTls;
    let mut adapter = akoe_net_mail::MailAdapter::new(settings);
    let e = akoe_net::Reader::observe(
        &mut adapter.reader,
        &s,
        &mut akoe_net_fake::MemoryCache::default(),
    )
    .await
    .unwrap_err();
    assert!(e.to_string().contains("STARTTLS"), "{e}");
    assert_eq!(plain.log().lines(), ["STARTTLS"]);
    let a = adapter.sender.attempt(&f).await;
    assert!(matches!(a, akoe_net::Attempt::Rejected { .. }), "{a:?}");
    assert_eq!(plain.smtp.log().count("AUTH"), 0);
}

/// An observation sends no `SELECT`, `STORE`, `EXPUNGE`, `APPEND`, `MOVE`
/// or fetch that marks a message read, whatever it finds (§AR-networks.4).
#[tokio::test]
async fn an_observation_changes_nothing_on_the_server() {
    let w = World::new().await;
    for (i, day) in ["2026-10-01", "2026-11-06", "2026-11-07"]
        .iter()
        .enumerate()
    {
        let raw = Mail::new()
            .id(&format!("<m{i}@example.org>"))
            .from("bo@example.org")
            .to("owner@example.org")
            .subject("Weekly order")
            .references(if i > 0 {
                "<m0@example.org>"
            } else {
                "<root@example.org>"
            })
            .text("Same as last week.")
            .attach("order.csv", "text/csv", b"kg,40")
            .build();
        w.imap.deliver("INBOX", raw, &format!("{day}T09:00:00Z"));
    }
    let before = w.imap.folders();
    for selection in [MailSelection::Filtered, MailSelection::AllDelivered] {
        observe_fresh(&w, &scope(Some("2026-11-05"), selection))
            .await
            .unwrap();
    }
    assert!(changes(&w.log()).is_empty(), "{:?}", changes(&w.log()));
    let after = w.imap.folders();
    for (b, a) in before.iter().zip(&after) {
        let flags = |f: &akoe_testkit::imap::Folder| -> Vec<_> {
            f.messages
                .iter()
                .map(|m| (m.uid, m.flags.clone()))
                .collect()
        };
        assert_eq!(flags(b), flags(a), "{}", b.name);
    }
}

fn crate_reply() -> akoe_net::Admitted {
    use akoe_model::payload::Payload;
    akoe_net::Admitted {
        number: akoe_model::OperationNumber(3),
        kind: akoe_model::operation::OperationKind::Send,
        payload: Payload::Send(akoe_model::payload::SendPayload {
            to: vec!["bo@example.org".into()],
            cc: vec![],
            subject: Some("Order".into()),
            label: None,
            body: "Hello Bo.".into(),
            reply_to: None,
        }),
        from: "owner@example.org".parse().unwrap(),
        owner: vec!["owner@example.org".parse().unwrap()],
        context: None,
    }
}
