//! What a read marks gone: a message whose last index row a read dropped is
//! marked gone from every declared folder only once a read finishes, so a
//! read cut between the folder a message left and the one it moved to marks
//! nothing and leaves the drop to the next that finishes, and only once it
//! has listed every folder of the account's mail scopes, its own or not
//! (§AR-networks.4, §FS-record.1.2).

use std::collections::BTreeSet;

use akoe_model::NativeId;
use akoe_model::scope::{MailSelection, NetworkScope};
use akoe_net::Reader;
use akoe_net_fake::MemoryCache;
use akoe_net_mail::MailAdapter;
use akoe_testkit::Mail;
use akoe_testkit::imap::{Action, Fault};

use crate::common::{World, observe, scope};
use crate::reader::{ana_october, bo_reply, owner_answer};

/// Bo's reply archived on the phone and a read cut before Archive marks
/// nothing; a read that finishes finds it there, and only once it is deleted
/// from Archive too does a read that finishes mark it (§AR-networks.4).
#[tokio::test]
async fn a_message_is_marked_gone_only_by_a_read_that_finished() {
    let w = World::new().await;
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    let bo = w.imap.deliver("INBOX", bo_reply(), "2026-11-10T09:14:03Z");
    let all = scope(None, MailSelection::AllDelivered);
    let mut cache = MemoryCache::default();
    observe(&w, &all, &mut cache).await.unwrap();
    w.imap.expunge("INBOX", bo);
    let archived = w
        .imap
        .deliver("Archive", bo_reply(), "2026-11-10T09:14:03Z");
    w.imap
        .fault(Fault::new("EXAMINE \"Archive\"", Action::Drop));
    let e = observe(&w, &all, &mut cache).await.unwrap_err();
    assert_eq!(e.to_string(), "read of Archive did not finish");
    assert!(cache.gone.is_empty(), "a cut read: {:?}", cache.gone);
    observe(&w, &all, &mut cache).await.unwrap();
    assert!(cache.gone.is_empty(), "found in Archive: {:?}", cache.gone);
    w.imap.expunge("Archive", archived);
    observe(&w, &all, &mut cache).await.unwrap();
    let b1: NativeId = "<b1@example.org>".parse().unwrap();
    assert_eq!(cache.gone, BTreeSet::from([b1]));
}

/// On an account whose second scope declares its own `sent`, `Sent/Sourcing`,
/// the first scope's read, which dropped the owner's answer's row in Sent,
/// lists that folder too before it marks, finds the answer moved there and
/// marks nothing gone: it is still the account's. Once it is deleted from
/// there too, the read of the scope holding the folder marks it
/// (§AR-networks.4).
#[tokio::test]
async fn a_message_moved_into_another_scopes_own_sent_is_not_marked_gone() {
    let w = World::new().await;
    w.imap.create("Sent/Sourcing", 12);
    let mut settings = w.settings();
    settings.folders.other_sent = vec!["Sent/Sourcing".to_owned()];
    let mut adapter = MailAdapter::new(settings);
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    let filed = w
        .imap
        .deliver("Sent", owner_answer(), "2026-10-03T10:00:02Z");
    let all = scope(None, MailSelection::AllDelivered);
    let mut sourcing = all.clone();
    if let NetworkScope::Mail(m) = &mut sourcing.network {
        m.sent = Some("Sent/Sourcing".to_owned());
    }
    let mut cache = MemoryCache::default();
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    w.imap.expunge("Sent", filed);
    let moved = w
        .imap
        .deliver("Sent/Sourcing", owner_answer(), "2026-10-03T10:00:02Z");
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    assert!(cache.gone.is_empty(), "moved there: {:?}", cache.gone);
    adapter.reader.observe(&sourcing, &mut cache).await.unwrap();
    assert!(cache.gone.is_empty(), "found there: {:?}", cache.gone);
    w.imap.expunge("Sent/Sourcing", moved);
    adapter.reader.observe(&sourcing, &mut cache).await.unwrap();
    let o1: NativeId = "<o1@example.org>".parse().unwrap();
    assert_eq!(cache.gone, BTreeSet::from([o1]));
}

/// Ana's mail under an 8-bit `Message-ID`, and Bo's with none, known by a
/// digest: no header search ever looks for either (§AR-networks.4.1).
pub(crate) fn unsearchable() -> [Vec<u8>; 2] {
    let ana = Mail::new()
        .id("<a2@m\u{fc}nchen.example.org>")
        .from("Ana <ana@m\u{fc}nchen.example.org>")
        .to("owner@example.org")
        .subject("Re: Seed potatoes")
        .date("Wed, 04 Nov 2026 09:00:00 +0000")
        .in_reply_to("<a1@example.org>")
        .references("<a1@example.org>")
        .text("And 10 kg more?")
        .build();
    let bo = Mail::new()
        .from("Bo <bo@example.org>")
        .to("owner@example.org")
        .subject("Re: Seed potatoes")
        .date("Thu, 05 Nov 2026 09:00:00 +0000")
        .in_reply_to("<a1@example.org>")
        .text("Friday, then.")
        .build();
    [ana, bo]
}

/// An account whose two other scopes declare a `sent` of their own,
/// `Sent/Sourcing` and `Sent/Sales`, so no scope reads every folder; its
/// adapter, and the scope reading INBOX, Archive and Sent.
pub(crate) fn three_sent(w: &World) -> (MailAdapter, akoe_model::Scope) {
    w.imap.create("Sent/Sourcing", 12);
    w.imap.create("Sent/Sales", 13);
    let mut settings = w.settings();
    settings.folders.other_sent = vec!["Sent/Sourcing".to_owned(), "Sent/Sales".to_owned()];
    let all = scope(None, MailSelection::AllDelivered);
    (MailAdapter::new(settings), all)
}

/// On an account whose scopes declare two `sent` folders besides Sent, no
/// scope reads every folder. The read that dropped the last rows of Ana's
/// and Bo's mail, deleted on the phone, lists the folders its scope does not
/// read before it marks, so it marks both, though no header search could
/// find either; the owner's answer, moved from Sent into `Sent/Sales`, gets
/// its row there and is not taken for gone (§AR-networks.4, §AR-networks.4.1).
#[tokio::test]
async fn a_read_lists_the_folders_its_scope_does_not_read_before_it_marks_any_gone() {
    let w = World::new().await;
    let (mut adapter, all) = three_sent(&w);
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    let filed = w
        .imap
        .deliver("Sent", owner_answer(), "2026-10-03T10:00:02Z");
    let [ana, bo] = unsearchable();
    let ana = w.imap.deliver("INBOX", ana, "2026-11-04T09:00:05Z");
    let bo = w.imap.deliver("INBOX", bo, "2026-11-05T09:00:05Z");
    let mut cache = MemoryCache::default();
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    w.imap.expunge("INBOX", ana);
    w.imap.expunge("INBOX", bo);
    w.imap.expunge("Sent", filed);
    w.imap
        .deliver("Sent/Sales", owner_answer(), "2026-10-03T10:00:02Z");
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    let gone: Vec<&str> = cache.gone.iter().map(NativeId::as_str).collect();
    let digest = gone.iter().any(|g| g.starts_with("akoe-digest:"));
    assert!(
        gone.contains(&"<a2@m\u{fc}nchen.example.org>") && digest,
        "{gone:?}"
    );
    assert_eq!(gone.len(), 2, "not the owner's answer: {gone:?}");
    let moved = cache
        .rows
        .iter()
        .filter(|r| r.location.folder == "Sent/Sales");
    assert_eq!(moved.count(), 1, "the owner's answer has its row there");
}

/// A read whose listing of a folder its scope does not read, made only to
/// mark, does not finish still answers as it read, and marks nothing gone
/// (§AR-networks.4, reading 2026-12-07).
#[tokio::test]
async fn a_read_whose_listing_made_to_mark_does_not_finish_still_answers() {
    let w = World::new().await;
    let (mut adapter, all) = three_sent(&w);
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    let [ana, _] = unsearchable();
    let ana = w.imap.deliver("INBOX", ana, "2026-11-04T09:00:05Z");
    let mut cache = MemoryCache::default();
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    w.imap.expunge("INBOX", ana);
    let refused = Action::No("[UNAVAILABLE] try later".into());
    w.imap.fault(Fault::new("EXAMINE \"Sent/Sales\"", refused));
    let o = adapter.reader.observe(&all, &mut cache).await.unwrap();
    assert_eq!(o.conversations.len(), 1);
    assert_eq!(o.conversations[0].messages.len(), 1, "{o:?}");
    assert!(cache.gone.is_empty(), "{:?}", cache.gone);
    assert_eq!(w.log().count("EXAMINE \"Sent/Sales\""), 1, "it was listed");
}

/// The drop a read whose listing made to mark did not finish could not mark
/// is not lost with it: the next read that finishes lists the other scopes'
/// folders and marks Ana's mail, deleted on the phone, though its id is 8-bit
/// and no header search could find it, and though that read drops no row of
/// it, the row being gone already (§AR-networks.4, §AR-networks.4.1).
#[tokio::test]
async fn a_drop_a_read_could_not_mark_is_marked_by_the_next_read_that_finishes() {
    let w = World::new().await;
    let (mut adapter, all) = three_sent(&w);
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    let [ana, _] = unsearchable();
    let ana = w.imap.deliver("INBOX", ana, "2026-11-04T09:00:05Z");
    let mut cache = MemoryCache::default();
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    w.imap.expunge("INBOX", ana);
    let refused = Action::No("[UNAVAILABLE] try later".into());
    w.imap.fault(Fault::new("EXAMINE \"Sent/Sales\"", refused));
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    assert!(cache.gone.is_empty(), "{:?}", cache.gone);
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    let a2: NativeId = "<a2@m\u{fc}nchen.example.org>".parse().unwrap();
    assert_eq!(cache.gone, BTreeSet::from([a2]));
    assert_eq!(w.log().count("EXAMINE \"Sent/Sales\""), 2, "listed again");
}

/// A read cut after it dropped the last row of Ana's mail, deleted on the
/// phone, marks nothing, as it may not have reached the folder the mail moved
/// to; the next read that finishes marks it, though it drops no row of it
/// (§AR-networks.4, §FS-record.1.2).
#[tokio::test]
async fn a_read_cut_after_a_drop_leaves_the_mark_to_the_next_read_that_finishes() {
    let w = World::new().await;
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    let [ana, _] = unsearchable();
    let ana = w.imap.deliver("INBOX", ana, "2026-11-04T09:00:05Z");
    let all = scope(None, MailSelection::AllDelivered);
    let mut cache = MemoryCache::default();
    observe(&w, &all, &mut cache).await.unwrap();
    w.imap.expunge("INBOX", ana);
    w.imap
        .fault(Fault::new("EXAMINE \"Archive\"", Action::Drop));
    let e = observe(&w, &all, &mut cache).await.unwrap_err();
    assert_eq!(e.to_string(), "read of Archive did not finish");
    assert!(cache.gone.is_empty(), "a cut read: {:?}", cache.gone);
    observe(&w, &all, &mut cache).await.unwrap();
    let a2: NativeId = "<a2@m\u{fc}nchen.example.org>".parse().unwrap();
    assert_eq!(cache.gone, BTreeSet::from([a2]));
}
