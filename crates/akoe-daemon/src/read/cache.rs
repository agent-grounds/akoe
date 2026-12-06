//! The reader's window onto the account's store during a read: the mail
//! index, which is cache, and the record facts a read selects by
//! (§AR-store.4, §AR-networks.4).
//!
//! Each call is one short transaction of its own: a store transaction cannot
//! be held across the read's network steps, and the index is cache, so a
//! read that fails halfway leaves only rows the next read would fetch again.
//! What the read observed is written afterwards, in one transaction
//! (§AR-overview.4.1).

use std::collections::BTreeSet;

use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::ScopeVersion;
use akoe_model::{ConversationKey, NativeId};
use akoe_net::cache::{CacheError, ReadCache, SelectedThread};
use akoe_store::{Store, StoreError, Tx};

/// The account's store as a read refills and reads it (§AR-networks.2).
pub struct StoreCache<'s> {
    store: &'s mut Store,
    sent: Option<String>,
}

impl<'s> StoreCache<'s> {
    /// The cache over `store`; `sent` is the scope's Sent folder, whose
    /// messages' recipients are the addresses the owner has written to.
    pub fn new(store: &'s mut Store, sent: Option<String>) -> Self {
        Self { store, sent }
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
        tx.commit().map_err(failed)
    }
}

fn failed(e: StoreError) -> CacheError {
    CacheError(e.to_string())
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

    fn drop_mail_row(&mut self, at: &MailLocation) -> Result<(), CacheError> {
        self.write(|tx| tx.drop_mail_row(at))
    }

    fn drop_stale_mail_rows(&mut self, folder: &str, uidvalidity: u32) -> Result<(), CacheError> {
        self.write(|tx| tx.drop_stale_mail_rows(folder, uidvalidity))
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

    fn written_to(&mut self) -> Result<BTreeSet<String>, CacheError> {
        let sent = self.sent.clone();
        self.read(|tx| tx.written_to(sent.as_deref()))
    }
}
