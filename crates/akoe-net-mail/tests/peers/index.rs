//! The mail index a cold read refills: the rows of one header fetch are
//! written in one call, so a store commits once per fetch rather than once
//! per message (§AR-networks.4, §AR-store.4).

use std::collections::BTreeSet;

use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::{MailSelection, ScopeVersion};
use akoe_model::{ConversationKey, NativeId};
use akoe_net::cache::{CacheError, ReadCache, SelectedThread};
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
    fn conversation_of(&mut self, id: &NativeId) -> Result<Option<ConversationKey>, CacheError> {
        self.inner.conversation_of(id)
    }
    fn selected_threads(&mut self, v: ScopeVersion) -> Result<Vec<SelectedThread>, CacheError> {
        self.inner.selected_threads(v)
    }
    fn written_to(&mut self) -> Result<BTreeSet<String>, CacheError> {
        self.inner.written_to()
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
            .subject("Crates")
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
