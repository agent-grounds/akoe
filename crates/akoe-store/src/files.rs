//! A store as a file: its backup, its restore, and the cache a rebuild
//! deletes (§AR-store.4, §AR-store.5).
//!
//! A backup is a consistent copy written with `VACUUM INTO` while the store is
//! open, marked with when it was taken; sessions are not in it, since none is
//! in the store. A restore puts a copy in place and marks the account
//! restored, with the time and the copy's date, so that it admits nothing new
//! until a person releases it (§AR-ledger.2 step 2).

use std::path::{Path, PathBuf};

use akoe_model::network::Shape;
use akoe_model::{CalendarDate, Network, Timestamp};
use rusqlite::OptionalExtension;

use crate::codec::T;
use crate::error::{Result, StoreError};
use crate::schema::{vacuum_into, version};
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
    /// is stopped, and marks it restored at `at` from the copy's date: when
    /// the copy was taken, or else the copy file's modification date
    /// (§AR-store.5). The copy is staged beside the store, opened, migrated
    /// and marked there, and only then renamed over it: a copy that cannot be
    /// read or written, or is no store this Akoe can open, leaves the old
    /// store as it was, and the file that replaces it is held from the moment
    /// it is in place (§AR-store.5.1).
    pub fn restore(copy: &Path, path: &Path, at: Timestamp) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let incoming = beside(path, ".restoring");
        if let Err(e) = stage(copy, &incoming, at) {
            discard(&incoming);
            return Err(e);
        }
        // The old store's journal would be read into the copy: it goes first.
        for suffix in ["-wal", "-shm"] {
            let p = beside(path, suffix);
            if p.exists() {
                std::fs::remove_file(&p)?;
            }
        }
        std::fs::rename(&incoming, path)?;
        let store = Store::open(path)?;
        tracing::info!("store restored");
        Ok(store)
    }
}

/// Copies `copy` to `incoming` and makes it the store a restore puts in
/// place: refused unless it opens as a store this Akoe can read, migrated,
/// marked restored, and left whole in its one file (§AR-store.5.1).
pub(crate) fn stage(copy: &Path, incoming: &Path, at: Timestamp) -> Result<()> {
    // What an earlier restore that stopped midway left beside the store.
    discard(incoming);
    std::fs::copy(copy, incoming)?;
    let modified = std::fs::metadata(copy)?
        .modified()
        .ok()
        .map(|t| Timestamp::new(t.into()).date());
    holds_a_store(incoming)?;
    let mut store = Store::open(incoming)?;
    let tx = store.begin()?;
    let date = tx
        .account()?
        .copied_at
        .map(Timestamp::date)
        .or(modified)
        .unwrap_or(at.date());
    tx.mark_restored(at, date)?;
    tx.commit()?;
    // Out of WAL mode, so the one file holds every page when it is renamed;
    // opening it as the store puts it back in WAL mode.
    let mode: String =
        store
            .conn()
            .pragma_update_and_check(None, "journal_mode", "DELETE", |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("delete") {
        return Err(StoreError::Corrupt("journal_mode"));
    }
    drop(store);
    Ok(())
}

/// Refuses a file that is not a whole store a version of Akoe wrote: one
/// SQLite cannot read, one that fails its check, and an empty or foreign
/// database, which has no schema version or no account row.
fn holds_a_store(file: &Path) -> Result<()> {
    let conn = rusqlite::Connection::open(file)?;
    let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(StoreError::NotAStore);
    }
    if version(&conn)? == 0 {
        return Err(StoreError::NotAStore);
    }
    let account: Option<i64> = conn
        .query_row("SELECT id FROM account WHERE id = 1", [], |r| r.get(0))
        .optional()
        .map_err(|_| StoreError::NotAStore)?;
    account.map(|_| ()).ok_or(StoreError::NotAStore)
}

/// `path` with `suffix` added to its file name.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy());
    path.with_file_name(format!("{}{suffix}", name.unwrap_or_default()))
}

/// Deletes a staged copy and its journal, wherever they are left.
fn discard(incoming: &Path) {
    for p in [
        incoming.to_owned(),
        beside(incoming, "-wal"),
        beside(incoming, "-shm"),
    ] {
        let _ = std::fs::remove_file(p);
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
