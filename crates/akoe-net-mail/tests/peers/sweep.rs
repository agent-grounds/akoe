//! The gone mark of a message no search finds is a property of a read that
//! finished listing every declared folder: such a read marks gone every
//! recorded message whose id is a digest or 8-bit, received in the days its
//! listing covers, that it holds no row of in any declared folder, so a
//! deleted cache, which forgets every drop, leaves no reply refused for good
//! (§AR-networks.4, §AR-networks.4.1).

use std::collections::{BTreeMap, BTreeSet};

use akoe_model::scope::{MailSelection, NetworkScope};
use akoe_model::{NativeId, Timestamp};
use akoe_net::Reader;
use akoe_net::observation::Observation;
use akoe_net_fake::MemoryCache;
use akoe_testkit::Mail;
use akoe_testkit::imap::{Action, Fault};

use crate::common::{OWNER, World, observe, scope};
use crate::gone::{three_sent, unsearchable};
use crate::reader::ana_october;

/// What the record holds after `o`: each message, with when the server
/// received it.
fn record_of(o: &Observation) -> BTreeMap<NativeId, Option<Timestamp>> {
    o.conversations
        .iter()
        .flat_map(|c| &c.messages)
        .map(|m| (m.native_id.clone(), m.received_at))
        .collect()
}

/// A cache deleted with the record kept: no row, no mark and no drop.
fn deleted(recorded: BTreeMap<NativeId, Option<Timestamp>>) -> MemoryCache {
    MemoryCache {
        recorded,
        ..MemoryCache::default()
    }
}

/// Ana's 8-bit mail and Bo's digest, deleted on the phone before the cache
/// was: no read holds a row of either to drop, and no search finds either. A
/// read cut before Archive marks neither; the next that finishes listing every
/// folder marks both, and only those (§AR-networks.4).
#[tokio::test]
async fn a_read_that_finished_marks_the_messages_a_deleted_cache_forgot() {
    let w = World::new().await;
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    let [ana, bo] = unsearchable();
    let ana = w.imap.deliver("INBOX", ana, "2026-11-04T09:00:05Z");
    let bo = w.imap.deliver("INBOX", bo, "2026-11-05T09:00:05Z");
    let all = scope(None, MailSelection::AllDelivered);
    let o = observe(&w, &all, &mut MemoryCache::default())
        .await
        .unwrap();
    let recorded = record_of(&o);
    assert_eq!(recorded.len(), 3);
    w.imap.expunge("INBOX", ana);
    w.imap.expunge("INBOX", bo);
    let mut cache = deleted(recorded.clone());
    w.imap
        .fault(Fault::new("EXAMINE \"Archive\"", Action::Drop));
    observe(&w, &all, &mut cache).await.unwrap_err();
    assert!(cache.gone.is_empty(), "a cut read: {:?}", cache.gone);
    let o = observe(&w, &all, &mut cache).await.unwrap();
    assert_eq!(o.conversations[0].messages.len(), 1, "{o:?}");
    let gone: Vec<&str> = cache.gone.iter().map(NativeId::as_str).collect();
    assert_eq!(gone.len(), 2, "{gone:?}");
    assert!(gone.contains(&"<a2@m\u{fc}nchen.example.org>"), "{gone:?}");
    assert!(
        gone.iter().any(|g| g.starts_with("akoe-digest:")),
        "{gone:?}"
    );
    // A store marks only what its record holds: with none, nothing.
    let mut empty = MemoryCache::default();
    observe(&w, &all, &mut empty).await.unwrap();
    assert!(empty.gone.is_empty(), "{:?}", empty.gone);
}

/// Under a scope that starts on 2026-11-05, a listing holds no row of a
/// message the server received before then, and may hold none of one it
/// received that day, as a server in another time zone dates it the day
/// before. So a read judges only what the server received from 2026-11-06:
/// after the cache was deleted, it marks the recorded 8-bit mail of
/// 2026-11-10 that left, and neither Ana's of 2026-11-04, still in INBOX with
/// no row, nor a digest received on 2026-11-05 (§AR-networks.4).
#[tokio::test]
async fn a_read_judges_only_the_days_its_listing_covers() {
    let w = World::new().await;
    let [ana, _] = unsearchable();
    w.imap.deliver("INBOX", ana, "2026-11-04T09:00:05Z");
    let all = scope(None, MailSelection::AllDelivered);
    let o = observe(&w, &all, &mut MemoryCache::default())
        .await
        .unwrap();
    let mut recorded = record_of(&o);
    assert_eq!(recorded.len(), 1);
    let at = |t: &str| Some(t.parse::<Timestamp>().unwrap());
    let that_day: NativeId = "akoe-digest:00112233445566778899aabbccddeeff"
        .parse()
        .unwrap();
    recorded.insert(that_day, at("2026-11-05T12:00:00Z"));
    let left: NativeId = "<c3@m\u{fc}nchen.example.org>".parse().unwrap();
    recorded.insert(left.clone(), at("2026-11-10T09:00:00Z"));
    let since = scope(Some("2026-11-05"), MailSelection::AllDelivered);
    let mut cache = deleted(recorded);
    observe(&w, &since, &mut cache).await.unwrap();
    assert_eq!(cache.gone, BTreeSet::from([left]));
}

/// On an account whose scopes declare `Sent/Sourcing` and `Sent/Sales`
/// besides Sent, the owner's mail with no `Message-ID`, filed into
/// `Sent/Sales` by the phone, has no row after the cache was deleted. A read
/// of the scope reading INBOX, Archive and Sent lists the other scopes'
/// folders before it marks, finds the mail there, and marks nothing; a read
/// after it, holding that row, lists nothing more (§AR-networks.4).
#[tokio::test]
async fn a_read_lists_the_other_scopes_folders_before_it_sweeps_and_only_then() {
    let w = World::new().await;
    let (mut adapter, all) = three_sent(&w);
    let filed = Mail::new()
        .from(OWNER)
        .to("ana@example.org")
        .subject("Prices")
        .date("Fri, 06 Nov 2026 10:00:00 +0000")
        .text("Ours go up in December.")
        .build();
    w.imap.deliver("Sent/Sales", filed, "2026-11-06T10:00:02Z");
    let mut sales = all.clone();
    if let NetworkScope::Mail(m) = &mut sales.network {
        m.sent = Some("Sent/Sales".to_owned());
    }
    let o = adapter
        .reader
        .observe(&sales, &mut MemoryCache::default())
        .await
        .unwrap();
    let recorded = record_of(&o);
    assert_eq!(recorded.len(), 1, "{o:?}");
    let mut cache = deleted(recorded);
    let listed = || w.log().count("EXAMINE \"Sent/Sales\"");
    let before = listed();
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    assert!(cache.gone.is_empty(), "found there: {:?}", cache.gone);
    assert_eq!(listed(), before + 1, "listed to sweep");
    adapter.reader.observe(&all, &mut cache).await.unwrap();
    assert_eq!(
        listed(),
        before + 1,
        "nothing to sweep, nothing more listed"
    );
}
