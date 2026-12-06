//! The reader's window onto the account's store during a read: the mail
//! index, which is cache, and the record facts a read selects by
//! (§AR-store.4, §AR-networks.4).
//!
//! Each call is one short transaction of its own: a store transaction cannot
//! be held across the read's network steps, and the index is cache, so a
//! read that fails halfway leaves only rows the next read would fetch again,
//! and the messages whose rows it dropped, which it marks nothing gone: the
//! next read that finishes does (§AR-networks.4).
//! The rows of one header fetch are one call, so one commit (§FS-record.1.1).
//! Each commit is held to the account's quota, which measures the whole file,
//! the index included: one that would pass it is not made, and the read fails
//! naming the quota (§AR-store.5.1, §FS-record.4.3.1). What the read observed
//! is written afterwards, in one transaction (§AR-overview.4.1).

use std::collections::BTreeSet;

use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::ScopeVersion;
use akoe_model::{ConversationKey, NativeId, Timestamp};
use akoe_net::cache::{CacheError, LabelledThread, ReadCache, SelectedThread};
use akoe_store::{Store, StoreError, Tx};

/// The account's store as a read refills and reads it (§AR-networks.2).
pub struct StoreCache<'s> {
    store: &'s mut Store,
    sent: Option<String>,
    quota: Option<u64>,
}

impl<'s> StoreCache<'s> {
    /// The cache over `store`; `sent` is the scope's Sent folder, whose
    /// messages' recipients are the addresses the owner has written to, and
    /// `quota` the account's declared quota in bytes, which every refill is
    /// held to.
    pub fn new(store: &'s mut Store, sent: Option<String>, quota: Option<u64>) -> Self {
        Self { store, sent, quota }
    }

    fn read<T>(
        &mut self,
        f: impl FnOnce(&Tx<'_>) -> Result<T, StoreError>,
    ) -> Result<T, CacheError> {
        let tx = self.store.read().map_err(failed)?;
        f(&tx).map_err(failed)
    }

    fn write(
        &mut self,
        f: impl FnOnce(&Tx<'_>) -> Result<(), StoreError>,
    ) -> Result<(), CacheError> {
        let tx = self.store.begin().map_err(failed)?;
        f(&tx).map_err(failed)?;
        tx.commit_within(self.quota).map_err(failed)
    }
}

fn failed(e: StoreError) -> CacheError {
    match e {
        StoreError::QuotaFull { bytes } => CacheError::QuotaFull { bytes },
        e => CacheError::Store(e.to_string()),
    }
}

impl ReadCache for StoreCache<'_> {
    fn mail_rows(
        &mut self,
        folder: &str,
        uidvalidity: u32,
    ) -> Result<Vec<MailIndexRow>, CacheError> {
        self.read(|tx| tx.mail_rows(folder, uidvalidity))
    }

    fn mail_rows_of(&mut self, id: &NativeId) -> Result<Vec<MailIndexRow>, CacheError> {
        self.read(|tx| tx.mail_rows_of(id))
    }

    fn mail_rows_naming(&mut self, id: &NativeId) -> Result<Vec<MailIndexRow>, CacheError> {
        self.read(|tx| tx.mail_rows_naming(id))
    }

    fn put_mail_row(&mut self, row: MailIndexRow) -> Result<(), CacheError> {
        self.write(|tx| tx.put_mail_row(&row))
    }

    fn put_mail_rows(&mut self, rows: Vec<MailIndexRow>) -> Result<(), CacheError> {
        self.write(|tx| rows.iter().try_for_each(|r| tx.put_mail_row(r)))
    }

    fn drop_mail_row(&mut self, at: &MailLocation) -> Result<(), CacheError> {
        self.write(|tx| tx.drop_mail_row(at))
    }

    fn drop_stale_mail_rows(&mut self, folder: &str, uidvalidity: u32) -> Result<(), CacheError> {
        self.write(|tx| tx.drop_stale_mail_rows(folder, uidvalidity))
    }

    fn mail_dropped(&mut self) -> Result<BTreeSet<NativeId>, CacheError> {
        self.read(|tx| tx.mail_dropped())
    }

    fn mail_unlocated(
        &mut self,
        declared: &[&str],
        since: Option<Timestamp>,
    ) -> Result<BTreeSet<NativeId>, CacheError> {
        self.read(|tx| tx.mail_unlocated(declared, since))
    }

    fn mark_mail_gone(
        &mut self,
        ids: &BTreeSet<NativeId>,
        declared: &[&str],
    ) -> Result<(), CacheError> {
        if ids.is_empty() {
            return Ok(());
        }
        self.write(|tx| {
            ids.iter()
                .try_for_each(|id| tx.mark_mail_gone(id, declared))
        })
    }

    fn conversation_of(&mut self, id: &NativeId) -> Result<Option<ConversationKey>, CacheError> {
        self.read(|tx| tx.conversation_of(id))
    }

    fn selected_threads(
        &mut self,
        version: ScopeVersion,
    ) -> Result<Vec<SelectedThread>, CacheError> {
        let rows = self.read(|tx| tx.selected_threads(version))?;
        Ok(rows
            .into_iter()
            .map(|r| SelectedThread {
                conversation: r.conversation,
                message_ids: r.message_ids,
                retired: r.retired,
            })
            .collect())
    }

    fn labelled_threads(&mut self) -> Result<Vec<LabelledThread>, CacheError> {
        let rows = self.read(|tx| tx.labelled_threads())?;
        Ok(rows
            .into_iter()
            .map(|r| LabelledThread {
                conversation: r.conversation,
                label: r.label,
                message_ids: r.message_ids,
            })
            .collect())
    }

    fn written_to(&mut self) -> Result<BTreeSet<String>, CacheError> {
        let sent = self.sent.clone();
        self.read(|tx| tx.written_to(sent.as_deref()))
    }

    fn own_unshown(&mut self) -> Result<BTreeSet<NativeId>, CacheError> {
        self.read(|tx| tx.accepted_unshown_ids())
    }
}

#[cfg(test)]
mod tests {
    use akoe_model::mail::MailHeaders;

    use super::*;

    fn row(uid: u32) -> MailIndexRow {
        MailIndexRow {
            location: MailLocation {
                folder: "INBOX".into(),
                uidvalidity: 7,
                uid,
            },
            headers: MailHeaders {
                message_id: Some(format!("<m{uid}@example.com>").parse().unwrap()),
                from: vec!["ana@example.com".into()],
                ..MailHeaders::default()
            },
            bcc: vec![],
            date: None,
            internal_date: "2026-12-01T09:00:00Z".parse().unwrap(),
            size: 100,
            flags: vec![],
            bulk: false,
            list_post: None,
        }
    }

    #[test]
    fn the_rows_of_one_header_fetch_are_written_in_one_transaction() {
        // §AR-store.4: the index is cache; a fetch's rows commit together.
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.sqlite")).unwrap();
        let mut cache = StoreCache::new(&mut store, Some("Sent".into()), None);
        cache.put_mail_rows((1..=3).map(row).collect()).unwrap();
        cache.put_mail_rows(vec![row(2)]).unwrap();
        let held = cache.mail_rows("INBOX", 7).unwrap();
        let uids: Vec<u32> = held.iter().map(|r| r.location.uid).collect();
        assert_eq!(uids, [1, 2, 3], "a row put again replaces its location's");
    }

    #[test]
    fn a_refill_that_would_pass_the_quota_is_not_written_and_names_it() {
        // §AR-store.5.1: the quota measures the whole file, the index among it, so a
        // commit of the index that would pass it is rolled back and names the quota.
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("store.sqlite")).unwrap();
        let before = store.record_bytes().unwrap();
        let quota = before + 1;
        let mut cache = StoreCache::new(&mut store, Some("Sent".into()), Some(quota));
        let refused = cache.put_mail_rows((1..=50).map(row).collect());
        assert_eq!(refused, Err(CacheError::QuotaFull { bytes: quota }));
        assert!(cache.mail_rows("INBOX", 7).unwrap().is_empty());
        assert_eq!(store.record_bytes().unwrap(), before);
        let mut cache = StoreCache::new(&mut store, Some("Sent".into()), Some(1 << 30));
        cache.put_mail_rows((1..=50).map(row).collect()).unwrap();
        assert_eq!(cache.mail_rows("INBOX", 7).unwrap().len(), 50);
    }
}
