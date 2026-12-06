//! A store as a file: its backup, its restore, and the cache a rebuild
//! deletes (§AR-store.4, §AR-store.5).
//!
//! A backup is a consistent copy written with `VACUUM INTO` while the store is
//! open, marked with when it was taken; sessions are not in it, since none is
//! in the store. A restore puts a copy in place and marks the account
//! restored, with the time and the copy's date, so that it admits nothing new
//! until a person releases it (§AR-ledger.2 step 2).

use std::path::Path;

use akoe_model::network::Shape;
use akoe_model::{CalendarDate, Network, Timestamp};

use crate::codec::T;
use crate::error::Result;
use crate::schema::vacuum_into;
use crate::store::{Store, Tx};

impl Store {
    /// Writes a consistent copy of the store to `dest`, which must not exist,
    /// and marks the copy with `at`, the time it was taken (§AR-store.5).
    pub fn backup_to(&self, dest: &Path, at: Timestamp) -> Result<()> {
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir)?;
        }
        vacuum_into(self.conn(), dest)?;
        let copy = rusqlite::Connection::open(dest)?;
        copy.execute("UPDATE account SET copied_at = ?1 WHERE id = 1", [T(at)])?;
        tracing::info!("store backed up");
        Ok(())
    }

    /// Puts the copy at `copy` in place as the store at `path`, whose account
    /// is stopped, opens it, and marks it restored at `at` from the copy's
    /// date: when the copy was taken, or else the copy file's modification
    /// date (§AR-store.5). The copy is written beside the store first and
    /// renamed over it, so a copy that cannot be read or written leaves the
    /// old store as it was.
    pub fn restore(copy: &Path, path: &Path, at: Timestamp) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let beside = |suffix: &str| {
            let name = path.file_name().map(|n| n.to_string_lossy());
            path.with_file_name(format!("{}{suffix}", name.unwrap_or_default()))
        };
        let incoming = beside(".restoring");
        if let Err(e) = std::fs::copy(copy, &incoming) {
            let _ = std::fs::remove_file(&incoming);
            return Err(e.into());
        }
        // The old store's journal would be read into the copy: it goes first.
        for suffix in ["-wal", "-shm"] {
            let p = beside(suffix);
            if p.exists() {
                std::fs::remove_file(&p)?;
            }
        }
        std::fs::rename(&incoming, path)?;
        let modified = std::fs::metadata(copy)?
            .modified()
            .ok()
            .map(|t| Timestamp::new(t.into()).date());
        let mut store = Store::open(path)?;
        let tx = store.begin()?;
        let date = tx
            .account()?
            .copied_at
            .map(Timestamp::date)
            .or(modified)
            .unwrap_or(at.date());
        tx.mark_restored(at, date)?;
        tx.commit()?;
        tracing::info!("store restored");
        Ok(store)
    }
}

impl Tx<'_> {
    /// Deletes every cache table: the mail index, the chat cache, and on a
    /// network read from its history the reactions. That changes no answer,
    /// only the cost of the next one (§AR-store.4).
    pub fn clear_cache(&self, network: Network) -> Result<()> {
        self.drop_mail_index()?;
        self.conn().execute("DELETE FROM chat_cache", [])?;
        if network.shape() == Shape::Reader {
            self.conn().execute("DELETE FROM reaction", [])?;
        }
        Ok(())
    }

    /// The date of the copy this store was restored from, if a restore still
    /// holds it (§FS-record.2.3).
    pub fn restored_copy(&self) -> Result<Option<CalendarDate>> {
        Ok(self.restore_hold()?.map(|r| r.copy))
    }
}
