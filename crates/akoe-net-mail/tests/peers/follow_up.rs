//! The mail sender's follow-ups on IMAP against the scripted peers: the Sent
//! filing, searched for before it appends again, and a label, set on
//! Gmail's own copy and owed nothing on a server without labels
//! (§AR-networks.4, §AR-ledger.3, §FS-sending.11).

use std::time::Duration;

use akoe_model::OperationNumber;
use akoe_net::Sender;
use akoe_net::send::{FollowUp, FollowUpKind, Frozen};
use akoe_net_mail::Server;
use akoe_testkit::imap::{Action, Fault};

use crate::common::World;
use crate::sender::frozen;

/// The Sent filing operation 7 owes for `f`.
pub(crate) fn filing(f: &Frozen) -> FollowUp {
    FollowUp {
        operation: OperationNumber(7),
        kind: FollowUpKind::SentFiling {
            folder: "Sent".into(),
        },
        frozen: f.clone(),
    }
}

/// §FS-sending.11's example: the `APPEND` times out but was stored; the next
/// pass finds the copy by its `Message-ID` and appends nothing, and no SMTP
/// session opens (§AR-ledger.3).
#[tokio::test]
async fn a_sent_filing_searches_before_it_appends_again() {
    let w = World::new().await;
    let f = frozen(&w, 7);
    w.imap.fault(Fault::new("APPEND", Action::ApplyThenHang));
    let mut settings = w.settings();
    settings.timeout = Duration::from_millis(400);
    let mut sender = akoe_net_mail::MailAdapter::new(settings).sender;
    assert!(sender.follow_up(&filing(&f)).await.is_err());
    assert!(sender.follow_up(&filing(&f)).await.is_ok());
    let sent = w.imap.folder("Sent").unwrap();
    assert_eq!(sent.messages.len(), 1);
    assert!(sent.messages[0].flags.contains("\\Seen"));
    let log = w.log();
    assert_eq!(log.count("APPEND"), 1);
    assert_eq!(log.count("UID SEARCH HEADER Message-ID"), 2);
    assert_eq!(w.smtp.connections(), 0);
}

/// Without a stored copy the filing appends once; a label costs nothing on
/// a server without labels (§AR-ledger.3).
#[tokio::test]
async fn a_sent_filing_appends_once_and_a_plain_server_owes_no_label() {
    let w = World::new().await;
    let f = frozen(&w, 7);
    let mut sender = w.adapter().sender;
    sender.follow_up(&filing(&f)).await.unwrap();
    sender.follow_up(&filing(&f)).await.unwrap();
    assert_eq!(w.imap.folder("Sent").unwrap().messages.len(), 1);
    let before = w.log().lines().len();
    let label = FollowUp {
        kind: FollowUpKind::Label {
            label: "suppliers".into(),
        },
        ..filing(&f)
    };
    sender.follow_up(&label).await.unwrap();
    assert_eq!(w.log().lines().len(), before, "no connection for a label");
}

/// On Gmail the server files the copy itself, and a label is set with
/// `X-GM-LABELS` on the sent copy (§FS-sending.11).
#[tokio::test]
async fn gmail_files_its_own_copy_and_takes_a_label() {
    let w = World::with(
        akoe_testkit::ImapConfig {
            gmail: true,
            ..Default::default()
        },
        Default::default(),
    )
    .await;
    let f = frozen(&w, 7);
    let mut settings = w.settings();
    settings.server = Server::Gmail;
    let mut sender = akoe_net_mail::MailAdapter::new(settings).sender;
    sender.follow_up(&filing(&f)).await.unwrap();
    assert!(
        w.log().lines().is_empty(),
        "Gmail files submitted mail itself"
    );
    w.imap
        .deliver("Sent", f.bytes.clone(), "2026-11-12T10:00:00Z");
    let label = FollowUp {
        kind: FollowUpKind::Label {
            label: "suppliers".into(),
        },
        ..filing(&f)
    };
    sender.follow_up(&label).await.unwrap();
    assert_eq!(
        w.log().count("UID STORE 1 +X-GM-LABELS"),
        1,
        "{:?}",
        w.log().lines()
    );
    let stored = w.imap.folder("Sent").unwrap();
    assert!(stored.messages[0].labels.contains("suppliers"));
}

/// A label already owed that holds a line break, as one admitted before
/// rendering refused it, never reaches the command line: the follow-up does
/// not finish, and no command but the reader's own reaches the server
/// (§AR-networks.4, §FS-privacy.2.2).
#[tokio::test]
async fn a_label_with_a_line_break_never_reaches_the_imap_line() {
    let w = World::with(
        akoe_testkit::ImapConfig {
            gmail: true,
            ..Default::default()
        },
        Default::default(),
    )
    .await;
    let f = frozen(&w, 7);
    w.imap
        .deliver("Sent", f.bytes.clone(), "2026-11-12T10:00:00Z");
    let mut settings = w.settings();
    settings.server = Server::Gmail;
    let mut sender = akoe_net_mail::MailAdapter::new(settings).sender;
    let label = FollowUp {
        kind: FollowUpKind::Label {
            label: "Leads\r\nA1 UID MOVE 1:* Trash\r\nX".into(),
        },
        ..filing(&f)
    };
    assert!(sender.follow_up(&label).await.is_err());
    let log = w.log();
    assert!(log.lines().is_empty(), "{:?}", log.lines());
    assert_eq!(w.imap.folder("Sent").unwrap().messages.len(), 1);
}

/// §AR-networks.7's example: on Gmail the label follow-up writes
/// `Suppliers/Café` as `Suppliers/Caf&AOk-`, IMAP's modified UTF-7, so a
/// server holding a quoted string to 7-bit takes it (§AR-networks.4.1).
#[tokio::test]
async fn a_label_past_ascii_is_written_in_modified_utf7() {
    let w = World::with(
        akoe_testkit::ImapConfig {
            gmail: true,
            ..Default::default()
        },
        Default::default(),
    )
    .await;
    let f = frozen(&w, 7);
    w.imap
        .deliver("Sent", f.bytes.clone(), "2026-11-12T10:00:00Z");
    let mut settings = w.settings();
    settings.server = Server::Gmail;
    let mut sender = akoe_net_mail::MailAdapter::new(settings).sender;
    let label = FollowUp {
        kind: FollowUpKind::Label {
            label: "Suppliers/Café".into(),
        },
        ..filing(&f)
    };
    sender.follow_up(&label).await.unwrap();
    let log = w.log();
    assert_eq!(
        log.count("UID STORE 1 +X-GM-LABELS (\"Suppliers/Caf&AOk-\")"),
        1,
        "{:?}",
        log.lines()
    );
    assert!(log.lines().iter().all(|l| l.is_ascii()));
    let stored = w.imap.folder("Sent").unwrap();
    assert!(stored.messages[0].labels.contains("Suppliers/Caf&AOk-"));
}

/// An account address whose domain is past ASCII, as `owner@müller.example.org`
/// is, still gets a 7-bit `Message-ID`: its domain is written in IDNA's ASCII
/// form, so the Sent filing can search for the copy and finishes
/// (§AR-networks.4.1, §AR-ledger.3).
#[tokio::test]
async fn an_idn_address_gets_a_message_id_its_follow_ups_can_search_for() {
    let w = World::new().await;
    let mut op = crate::sender::reply(7);
    op.from = "owner@müller.example.org".parse().unwrap();
    op.owner = vec![op.from.clone()];
    let mut sender = w.adapter().sender;
    let f = sender.render(&op).unwrap();
    let id = f.native_id.clone().unwrap();
    assert!(id.as_str().is_ascii(), "{id}");
    assert!(id.as_str().starts_with("<akoe.7."), "{id}");
    assert!(id.as_str().ends_with("@xn--mller-kva.example.org>"), "{id}");
    sender.follow_up(&filing(&f)).await.unwrap();
    sender.follow_up(&filing(&f)).await.unwrap();
    assert_eq!(w.imap.folder("Sent").unwrap().messages.len(), 1);
    assert_eq!(w.log().count("APPEND"), 1);
}
