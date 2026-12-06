//! What a read marks gone: a message whose last index row a read dropped is
//! marked gone from every declared folder only once that read finishes, so a
//! read cut between the folder a message left and the one it moved to marks
//! nothing (§AR-networks.4, §FS-record.1.2).

use std::collections::BTreeSet;

use akoe_model::NativeId;
use akoe_model::scope::{MailSelection, NetworkScope};
use akoe_net::Reader;
use akoe_net_fake::MemoryCache;
use akoe_net_mail::MailAdapter;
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
/// the first scope's read does not list that folder, so it marks nothing gone:
/// the owner's answer moved there from Sent is still the account's. Only the
/// read of the scope that lists every folder marks it, once it is deleted
/// from there too (§AR-networks.4).
#[tokio::test]
async fn a_read_that_does_not_list_another_scopes_own_sent_marks_nothing_gone() {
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
    assert!(cache.gone.is_empty(), "not listed: {:?}", cache.gone);
    adapter.reader.observe(&sourcing, &mut cache).await.unwrap();
    assert!(cache.gone.is_empty(), "found there: {:?}", cache.gone);
    w.imap.expunge("Sent/Sourcing", moved);
    adapter.reader.observe(&sourcing, &mut cache).await.unwrap();
    let o1: NativeId = "<o1@example.org>".parse().unwrap();
    assert_eq!(cache.gone, BTreeSet::from([o1]));
}
