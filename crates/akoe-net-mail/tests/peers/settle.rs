//! Settle against the scripted IMAP peer: `UID MOVE` into the archive folder
//! on a connection of its own, refused without `MOVE` or without an archive
//! folder (§AR-networks.4, §FS-interfaces.3.3).

use akoe_model::ConversationKey;
use akoe_model::diagnosis::SettleRefusal;
use akoe_model::mail::MailLocation;
use akoe_net::Adapter;
use akoe_net::{Settle, Settler, ThreadRef};
use akoe_net_mail::Server;
use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{ImapConfig, Mail};

use crate::common::{World, settle};

fn msg(id: &str, from: &str) -> Vec<u8> {
    Mail::new()
        .id(id)
        .from(from)
        .to("owner@example.org")
        .subject("Order 12")
        .text("Order 12 is ready.")
        .build()
}

/// §AR-networks.4's settle example: a supplier's two messages in INBOX and
/// the owner's answer in Sent.
pub(crate) fn k12(w: &World) -> (u32, u32) {
    let a = w.imap.deliver(
        "INBOX",
        msg("<s1@supplier.example.org>", "orders@supplier.example.org"),
        "2026-11-10T09:00:00Z",
    );
    let b = w.imap.deliver(
        "INBOX",
        msg("<s2@supplier.example.org>", "orders@supplier.example.org"),
        "2026-11-11T09:00:00Z",
    );
    w.imap.deliver_with_flags(
        "Sent",
        msg("<o1@example.org>", "owner@example.org"),
        "2026-11-10T10:00:00Z",
        &["\\Seen"],
    );
    (a, b)
}

pub(crate) fn thread(indexed: Vec<MailLocation>) -> ThreadRef {
    ThreadRef {
        conversation: ConversationKey(12),
        message_ids: [
            "<s1@supplier.example.org>",
            "<s2@supplier.example.org>",
            "<o1@example.org>",
        ]
        .iter()
        .map(|i| i.parse().unwrap())
        .collect(),
        indexed,
        archive: Some("Archive".into()),
    }
}

fn at(folder: &str, uidvalidity: u32, uid: u32) -> MailLocation {
    MailLocation {
        folder: folder.into(),
        uidvalidity,
        uid,
    }
}

/// From the index: `SELECT INBOX` and one `UID MOVE` into Archive; Sent is
/// left alone and the messages stay unread (§AR-networks.4).
#[tokio::test]
async fn settle_moves_the_indexed_messages_and_keeps_their_flags() {
    let w = World::new().await;
    let (a, b) = k12(&w);
    let t = thread(vec![at("INBOX", 7, a), at("INBOX", 7, b), at("Sent", 9, 1)]);
    assert_eq!(settle(&w, &t).await, Settle::Settled);
    let log = w.log();
    assert_eq!(log.starting("SELECT"), ["SELECT \"INBOX\""]);
    assert_eq!(
        log.starting("UID MOVE"),
        [format!("UID MOVE {a}:{b} \"Archive\"")]
    );
    assert_eq!(log.count("UID SEARCH"), 0, "the index found them");
    assert_eq!(
        log.count("STORE") + log.count("EXPUNGE") + log.count("COPY"),
        0
    );
    let archive = w.imap.folder("Archive").unwrap();
    assert_eq!(archive.messages.len(), 2);
    assert!(
        archive.messages.iter().all(|m| m.flags.is_empty()),
        "still unread"
    );
    assert!(w.imap.folder("INBOX").unwrap().messages.is_empty());
    assert_eq!(w.imap.folder("Sent").unwrap().messages.len(), 1);
}

/// An account split by scope, each with an archive of its own: the move goes
/// into the archive the request's scope names, not the first one declared,
/// and never into a folder the account does not declare (§AR-networks.4.1).
#[tokio::test]
async fn settle_moves_into_the_archive_of_the_requests_scope() {
    let w = World::new().await;
    w.imap.create("Archive/Sourcing", 10);
    let (a, b) = k12(&w);
    let mut settings = w.settings();
    settings.folders.archives = vec!["Archive".into(), "Archive/Sourcing".into()];
    let mut t = thread(vec![at("INBOX", 7, a), at("INBOX", 7, b)]);
    t.archive = Some("Elsewhere".into());
    let mut settler = akoe_net_mail::MailAdapter::new(settings).settler;
    let s = settler.settle(&t).await;
    assert_eq!(s, Settle::Refused(SettleRefusal::NoArchiveFolder));
    assert_eq!(w.log().count("UID MOVE"), 0);
    t.archive = Some("Archive/Sourcing".into());
    assert_eq!(settler.settle(&t).await, Settle::Settled);
    assert_eq!(
        w.log().starting("UID MOVE"),
        [format!("UID MOVE {a}:{b} \"Archive/Sourcing\"")]
    );
    assert_eq!(w.imap.folder("Archive/Sourcing").unwrap().messages.len(), 2);
    assert!(w.imap.folder("Archive").unwrap().messages.is_empty());
}

/// With no index, as after the cache was deleted, the messages are found by
/// `Message-ID`; a repeat finds nothing left and is `Settled` with no move.
#[tokio::test]
async fn settle_without_an_index_searches_and_a_repeat_is_success() {
    let w = World::new().await;
    k12(&w);
    w.imap.renumber("INBOX", 17);
    let t = thread(vec![at("INBOX", 7, 1)]);
    assert_eq!(settle(&w, &t).await, Settle::Settled);
    assert_eq!(w.log().count("UID SEARCH OR HEADER Message-ID"), 1);
    assert_eq!(w.imap.folder("Archive").unwrap().messages.len(), 2);
    assert_eq!(settle(&w, &thread(vec![])).await, Settle::Settled);
    assert_eq!(w.log().count("UID MOVE"), 1, "nothing left to move");
}

/// A server without `MOVE` is refused, never served by `COPY` and
/// `EXPUNGE`, and the adapter stops offering settle.
#[tokio::test]
async fn a_server_without_move_is_refused() {
    let w = World::with(
        ImapConfig {
            offers_move: false,
            ..Default::default()
        },
        Default::default(),
    )
    .await;
    let (a, _) = k12(&w);
    let mut settler = w.adapter().settler;
    assert!(settler.facts().can_settle);
    let s = settler.settle(&thread(vec![at("INBOX", 7, a)])).await;
    assert_eq!(s, Settle::Refused(SettleRefusal::NoMove));
    assert!(!settler.facts().can_settle);
    let log = w.log();
    assert_eq!(
        log.count("SELECT") + log.count("UID COPY") + log.count("EXPUNGE"),
        0
    );
}

/// No archive folder, or Gmail, is refused before any connection.
#[tokio::test]
async fn no_archive_folder_and_gmail_are_refused_without_a_connection() {
    let w = World::new().await;
    let mut settings = w.settings();
    settings.folders.archives.clear();
    let mut settler = akoe_net_mail::MailAdapter::new(settings.clone()).settler;
    let s = settler.settle(&thread(vec![])).await;
    assert_eq!(s, Settle::Refused(SettleRefusal::NoArchiveFolder));
    settings.folders.archives = vec!["Archive".into()];
    // A request whose own scope reads no archive is refused too.
    let mut bare = thread(vec![]);
    bare.archive = None;
    let s = akoe_net_mail::MailAdapter::new(settings.clone())
        .settler
        .settle(&bare)
        .await;
    assert_eq!(s, Settle::Refused(SettleRefusal::NoArchiveFolder));
    settings.server = Server::Gmail;
    let mut settler = akoe_net_mail::MailAdapter::new(settings).settler;
    let s = settler.settle(&thread(vec![])).await;
    assert_eq!(s, Settle::Refused(SettleRefusal::GmailUnproven));
    assert!(w.log().lines().is_empty());
}

/// A search that does not finish is `Failed`, never `Settled`; a move the
/// server refuses is `Refused` with the server's own reason, its response
/// code included, and never a library's rendering of it
/// (§FS-interfaces.3.3.1).
#[tokio::test]
async fn an_unfinished_search_fails_and_a_refused_move_is_refused() {
    let w = World::new().await;
    k12(&w);
    w.imap.fault(Fault::new("UID SEARCH", Action::Drop));
    assert!(matches!(
        settle(&w, &thread(vec![])).await,
        Settle::Failed(_)
    ));
    for (refusal, why) in [
        (
            Action::No("[OVERQUOTA] Archive is over quota".into()),
            "[OVERQUOTA] Archive is over quota",
        ),
        (
            Action::No("[TRYCREATE] Mailbox doesn't exist".into()),
            "[TRYCREATE] Mailbox doesn't exist",
        ),
        (Action::Bad("Command Error. 12".into()), "Command Error. 12"),
    ] {
        w.imap.fault(Fault::new("UID MOVE", refusal));
        let refused = SettleRefusal::ServerRefused(why.into());
        assert_eq!(
            refused.to_string(),
            format!("the server refused the move: {why}")
        );
        assert_eq!(settle(&w, &thread(vec![])).await, Settle::Refused(refused));
    }
    assert_eq!(w.imap.folder("INBOX").unwrap().messages.len(), 2);
}

/// A notice with no `Message-ID`, so its thread is known by a digest alone,
/// which only the index can find (§AR-networks.4.1).
fn notice(w: &World) -> (ThreadRef, u32) {
    w.imap.create("Suppliers", 11);
    let bare = Mail::new()
        .from("notices@supplier.example.org")
        .to("owner@example.org")
        .subject("Stock notice")
        .text("Stock is low.")
        .build();
    let uid = w.imap.deliver("INBOX", bare, "2026-11-10T09:00:00Z");
    let digest = format!("akoe-digest:{}", "0".repeat(32));
    let t = ThreadRef {
        conversation: ConversationKey(13),
        message_ids: vec![digest.parse().unwrap()],
        indexed: vec![at("INBOX", 7, uid)],
        archive: Some("Archive".into()),
    };
    (t, uid)
}

/// A digest-only thread on a scope reading two folders: the folder with no
/// index row is passed over, not failed, so the move is `Settled`, and so is
/// a repeat on the stale index, and one after a read found it in Archive
/// (§AR-networks.4: a settle that failed halfway finishes when asked again).
#[tokio::test]
async fn a_digest_only_thread_settles_over_two_folders_and_again() {
    let w = World::new().await;
    let (mut t, uid) = notice(&w);
    let mut settings = w.settings();
    settings.folders.incoming = vec!["INBOX".into(), "Suppliers".into()];
    let mut settler = akoe_net_mail::MailAdapter::new(settings).settler;
    assert_eq!(settler.settle(&t).await, Settle::Settled);
    assert_eq!(
        w.log().starting("UID MOVE"),
        [format!("UID MOVE {uid} \"Archive\"")]
    );
    assert!(w.imap.folder("INBOX").unwrap().messages.is_empty());
    assert_eq!(w.imap.folder("Archive").unwrap().messages.len(), 1);
    // Asked again before a read, on the index's stale INBOX row.
    assert_eq!(settler.settle(&t).await, Settle::Settled);
    // After a read: the index holds the message in Archive alone.
    t.indexed = vec![at("Archive", 8, 1)];
    assert_eq!(settler.settle(&t).await, Settle::Settled);
    assert_eq!(w.log().count("UID SEARCH"), 0, "a digest is never searched");
    // A row under a UIDVALIDITY the folder no longer has locates nothing,
    // and an empty index never shows the thread settled.
    t.indexed = vec![at("INBOX", 6, uid)];
    assert!(matches!(settler.settle(&t).await, Settle::Failed(_)));
    t.indexed.clear();
    assert!(matches!(settler.settle(&t).await, Settle::Failed(_)));
}
