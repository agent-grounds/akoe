//! What a read costs as a mailbox grows: the rows of one header fetch are
//! written to the mail index in one call, so a store commits once per fetch
//! rather than once per message, and each thread is named from its own
//! messages rather than by a scan of the mailbox (§AR-networks.4,
//! §AR-store.4, §FS-record.1.1).

use std::collections::BTreeSet;

use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::{MailSelection, ScopeVersion};
use akoe_model::{ConversationKey, NativeId, Timestamp};
use akoe_net::cache::{CacheError, LabelledThread, ReadCache, SelectedThread};
use akoe_net_fake::MemoryCache;
use akoe_testkit::Mail;

use crate::common::{OWNER, World, observe, scope};

/// A memory cache that counts how the index is written.
#[derive(Default)]
struct Counting {
    inner: MemoryCache,
    singles: usize,
    batches: Vec<usize>,
}

impl ReadCache for Counting {
    fn mail_rows(&mut self, f: &str, v: u32) -> Result<Vec<MailIndexRow>, CacheError> {
        self.inner.mail_rows(f, v)
    }
    fn mail_rows_of(&mut self, id: &NativeId) -> Result<Vec<MailIndexRow>, CacheError> {
        self.inner.mail_rows_of(id)
    }
    fn mail_rows_naming(&mut self, id: &NativeId) -> Result<Vec<MailIndexRow>, CacheError> {
        self.inner.mail_rows_naming(id)
    }
    fn put_mail_row(&mut self, row: MailIndexRow) -> Result<(), CacheError> {
        self.singles += 1;
        self.inner.put_mail_row(row)
    }
    fn put_mail_rows(&mut self, rows: Vec<MailIndexRow>) -> Result<(), CacheError> {
        self.batches.push(rows.len());
        self.inner.put_mail_rows(rows)
    }
    fn drop_mail_row(&mut self, at: &MailLocation) -> Result<(), CacheError> {
        self.inner.drop_mail_row(at)
    }
    fn drop_stale_mail_rows(&mut self, f: &str, v: u32) -> Result<(), CacheError> {
        self.inner.drop_stale_mail_rows(f, v)
    }
    fn mail_dropped(&mut self) -> Result<BTreeSet<NativeId>, CacheError> {
        self.inner.mail_dropped()
    }
    fn mail_unlocated(
        &mut self,
        declared: &[&str],
        since: Option<Timestamp>,
    ) -> Result<BTreeSet<NativeId>, CacheError> {
        self.inner.mail_unlocated(declared, since)
    }
    fn mark_mail_gone(
        &mut self,
        ids: &BTreeSet<NativeId>,
        declared: &[&str],
    ) -> Result<(), CacheError> {
        self.inner.mark_mail_gone(ids, declared)
    }
    fn conversation_of(&mut self, id: &NativeId) -> Result<Option<ConversationKey>, CacheError> {
        self.inner.conversation_of(id)
    }
    fn selected_threads(&mut self, v: ScopeVersion) -> Result<Vec<SelectedThread>, CacheError> {
        self.inner.selected_threads(v)
    }
    fn labelled_threads(&mut self) -> Result<Vec<LabelledThread>, CacheError> {
        self.inner.labelled_threads()
    }
    fn written_to(&mut self) -> Result<BTreeSet<String>, CacheError> {
        self.inner.written_to()
    }
    fn own_unshown(&mut self) -> Result<BTreeSet<NativeId>, CacheError> {
        self.inner.own_unshown()
    }
}

#[tokio::test]
async fn a_cold_read_writes_the_index_one_header_fetch_at_a_time() {
    let w = World::new().await;
    for n in 0..450 {
        let m = Mail::new()
            .id(&format!("<m{n}@example.com>"))
            .from("ana@example.com")
            .to(OWNER)
            .subject(&format!("Order {n}"))
            .text("Ten.");
        w.imap.deliver("INBOX", m.build(), "2026-12-01T09:00:00Z");
    }
    let mut cache = Counting::default();
    let seen = observe(&w, &scope(None, MailSelection::AllDelivered), &mut cache)
        .await
        .unwrap();
    assert_eq!(seen.conversations.len(), 450);
    assert_eq!(cache.singles, 0, "no row is written alone");
    assert_eq!(cache.batches, [200, 200, 50], "one write per header fetch");
    assert_eq!(cache.inner.rows.len(), 450);
}

#[tokio::test]
async fn each_thread_is_named_by_its_own_first_message_wherever_its_copy_is() {
    // §FS-interfaces.3.4: the title is the subject of the current first message.
    let w = World::new().await;
    let mine = Mail::new()
        .id("<o1@example.org>")
        .from(OWNER)
        .to("ana@example.com")
        .subject("Seed potatoes")
        .text("Ten crates?");
    w.imap.deliver("Sent", mine.build(), "2026-12-01T09:00:00Z");
    for n in 0..30 {
        let m = Mail::new()
            .id(&format!("<m{n}@example.com>"))
            .from("bo@example.com")
            .to(OWNER)
            .subject(&format!("Order {n}"))
            .text("Ten.");
        w.imap.deliver("INBOX", m.build(), "2026-12-01T08:00:00Z");
    }
    let reply = Mail::new()
        .id("<a1@example.com>")
        .from("ana@example.com")
        .to(OWNER)
        .subject("Re: Seed potatoes")
        .in_reply_to("<o1@example.org>")
        .text("Yes.");
    w.imap
        .deliver("INBOX", reply.build(), "2026-12-01T10:00:00Z");
    let seen = observe(
        &w,
        &scope(None, MailSelection::AllDelivered),
        &mut MemoryCache::default(),
    )
    .await
    .unwrap();
    assert_eq!(seen.conversations.len(), 31);
    for c in &seen.conversations {
        let first = c.messages[0].native_id.to_string();
        let name = c.venue.name.as_deref().unwrap_or_default();
        match first.strip_prefix("<m") {
            Some(rest) => assert_eq!(name, format!("Order {}", rest.split('@').next().unwrap())),
            None => assert_eq!(
                (first.as_str(), name),
                ("<o1@example.org>", "Seed potatoes")
            ),
        }
    }
}

/// One mail to the owner whose `References` names two thousand made-up ids,
/// folded as a real header is: the read keeps the first and the last 19, as
/// a mail client trims them, so completing its thread costs each folder not
/// listed whole a few searches rather than hundreds, and the index names
/// those 20 alone (§AR-networks.4 step 3, §FS-record.1.1.1).
#[tokio::test]
async fn a_mail_naming_thousands_of_ids_costs_a_read_a_few_searches() {
    let w = World::new().await;
    let ids: Vec<String> = (0..2000).map(|n| format!("<{n}@x.example.com>")).collect();
    let folded: Vec<String> = ids.chunks(10).map(|c| c.join(" ")).collect();
    let m = Mail::new()
        .id("<s1@x.example.com>")
        .from("ana@example.com")
        .to(OWNER)
        .subject("Hi")
        .in_reply_to("<1999@x.example.com>")
        .references(&folded.join("\r\n "))
        .text("Hi.");
    w.imap.deliver("INBOX", m.build(), "2026-12-01T09:00:00Z");
    let mut cache = MemoryCache::default();
    let filtered = scope(Some("2026-11-05"), MailSelection::Filtered);
    let seen = observe(&w, &filtered, &mut cache).await.unwrap();
    assert_eq!(seen.conversations.len(), 1);
    let searches = w.log().count("UID SEARCH OR HEADER");
    assert!(searches <= 6, "{searches} completion searches");
    let kept: Vec<String> = cache.rows[0]
        .headers
        .references
        .iter()
        .map(|id| id.to_string())
        .collect();
    assert_eq!(kept.len(), 20);
    assert_eq!(kept[0], ids[0]);
    assert_eq!(kept[1..], ids[1981..]);
}
