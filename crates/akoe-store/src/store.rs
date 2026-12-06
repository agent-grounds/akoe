//! The open store and its transactions (§AR-store.1, §AR-store.5).
//!
//! The account's actor holds the only [`Store`] of its account
//! (§AR-overview.3), so every write goes through one connection. A [`Tx`] is
//! one transaction: admission, the mark, the record of an outcome, a read's
//! observations each take one (§AR-ledger.2, §AR-ledger.3, §AR-overview.4.1).
//! A commit that grows the record checks the quota first; the ledger's Mark
//! and Record and a follow-up commit without it (§AR-store.5).

use std::path::{Path, PathBuf};

use akoe_model::{AccountName, AccountUuid};
use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::codec::S;
use crate::error::{Result, StoreError};
use crate::schema::{self, MIGRATIONS, Migrated};

/// The file name of an account's store in its directory (§AR-store.1).
pub const STORE_FILE: &str = "store.sqlite";

/// One account's open store.
pub struct Store {
    conn: Connection,
    path: PathBuf,
    migrated: Migrated,
}

/// One transaction on a store; dropped without [`Tx::commit`], it writes
/// nothing.
pub struct Tx<'s> {
    tx: Transaction<'s>,
}

impl Store {
    /// Where `account`'s store lives under Akoe's state directory, such as
    /// `~/.local/state/akoe/mail-me/store.sqlite` (§AR-store.1).
    pub fn path_for(state_dir: &Path, account: &AccountName) -> PathBuf {
        state_dir.join(account.as_str()).join(STORE_FILE)
    }

    /// Opens the store at `path`, creating it and its directory if absent, in
    /// WAL mode with `synchronous = FULL`, so a committed transaction survives
    /// a power cut; migrates it forward, or refuses a store newer than this
    /// Akoe (§AR-store.1). A new store gets its account's internal UUID
    /// (§FS-names.4.1).
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut conn = Connection::open(path)?;
        let mode: String =
            conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(StoreError::Corrupt("journal_mode"));
        }
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let migrated = schema::migrate_with(&mut conn, path, MIGRATIONS)?;
        conn.execute(
            "INSERT OR IGNORE INTO account (id, uuid) VALUES (1, ?1)",
            [S(AccountUuid::new_random())],
        )?;
        Ok(Store {
            conn,
            path: path.to_owned(),
            migrated,
        })
    }

    /// The file this store is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What opening did to the schema.
    pub fn migrated(&self) -> &Migrated {
        &self.migrated
    }

    /// Begins a transaction that will write.
    pub fn begin(&mut self) -> Result<Tx<'_>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Ok(Tx { tx })
    }

    /// Begins a transaction that only reads, such as building an answer.
    pub fn read(&mut self) -> Result<Tx<'_>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Deferred)?;
        Ok(Tx { tx })
    }

    /// The record's size in bytes, which the quota is compared to and
    /// `status` reports (§AR-store.5).
    pub fn record_bytes(&self) -> Result<u64> {
        bytes_of(&self.conn)
    }

    /// Compacts the file with `VACUUM`, after a purge has committed: the
    /// bytes it deleted from rows smaller than a page free no page, so only a
    /// rewrite lowers the size by them; the log is then truncated, so the file
    /// on disk shrinks too (§AR-store.5.1). It rewrites the whole file, so
    /// nothing else runs it.
    pub fn compact(&mut self) -> Result<()> {
        self.conn.execute_batch("VACUUM")?;
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// The connection, for the files module.
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }
}

impl Tx<'_> {
    /// Commits.
    pub fn commit(self) -> Result<()> {
        self.tx.commit()?;
        Ok(())
    }

    /// Commits a transaction that grows the record, unless the file would then
    /// pass `quota`: then nothing is committed and the quota is named. One
    /// that leaves the file at the quota exactly is made, and the quota is
    /// then full (§AR-store.5.1, §FS-record.4.3).
    pub fn commit_within(self, quota: Option<u64>) -> Result<()> {
        if let Some(q) = quota {
            let bytes = self.record_bytes()?;
            if bytes > q {
                drop(self.tx);
                tracing::warn!(bytes, quota = q, "commit refused: record quota passed");
                return Err(StoreError::QuotaFull { bytes: q });
            }
        }
        self.commit()
    }

    /// The record's size as this transaction would leave it.
    pub fn record_bytes(&self) -> Result<u64> {
        bytes_of(&self.tx)
    }

    /// The connection every query runs on.
    pub(crate) fn conn(&self) -> &Connection {
        &self.tx
    }

    /// The account's next observation sequence number, which every recorded
    /// fact carries and `wait`'s cursor compares (§AR-rpc.2).
    pub(crate) fn next_seq(&self) -> Result<i64> {
        Ok(self.conn().query_row(
            "UPDATE account SET seq = seq + 1 WHERE id = 1 RETURNING seq",
            [],
            |r| r.get(0),
        )?)
    }
}

/// Whether a record of `bytes` has reached `quota`, which makes the quota
/// full (§FS-record.4.3, §AR-store.5.1).
pub fn quota_reached(bytes: u64, quota: u64) -> bool {
    bytes >= quota
}

/// The pages that hold the record times the page size: the file's pages less
/// those on SQLite's freelist, which the file reuses before it grows; a purge
/// lowers it once [`Store::compact`] has rewritten the file (§AR-store.5.1).
fn bytes_of(conn: &Connection) -> Result<u64> {
    let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
    let free: i64 = conn.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
    let size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
    Ok(crate::codec::u(
        pages.saturating_sub(free).saturating_mul(size),
    ))
}
