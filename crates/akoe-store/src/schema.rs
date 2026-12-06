//! The schema's version and its forward migrations (§AR-store.1).
//!
//! The version is `PRAGMA user_version`. Opening a store migrates it forward in
//! one transaction, after writing a copy beside it with `VACUUM INTO`
//! (§AR-store.5), and refuses a store newer than this Akoe. A migration only
//! adds: it never drops a record table's rows, re-spells a stored room, or
//! changes an issued id or an ordinal.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::error::{Result, StoreError};
use crate::schema_v1::V1;
use crate::schema_v2::V2;
use crate::schema_v3::V3;
use crate::schema_v4::V4;

/// One step forward: the SQL that takes a store from `to - 1` to `to`.
pub(crate) struct Migration {
    /// The version the step reaches.
    pub to: u32,
    /// Its SQL, run in the migration's transaction.
    pub sql: &'static str,
}

/// Every migration, in order.
pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration { to: 1, sql: V1 },
    Migration { to: 2, sql: V2 },
    Migration { to: 3, sql: V3 },
    Migration { to: 4, sql: V4 },
];

/// The schema version this Akoe writes.
pub const SCHEMA_VERSION: u32 = 4;

/// What opening did to the schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Migrated {
    /// The version the file had; 0 for a new file.
    pub from: u32,
    /// The version it has now.
    pub to: u32,
    /// The copy written beside the store before the migration, if one ran on
    /// a store that already held a schema.
    pub backup: Option<PathBuf>,
}

/// Reads the file's schema version.
pub(crate) fn version(conn: &Connection) -> Result<u32> {
    let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    u32::try_from(v).map_err(|_| StoreError::Corrupt("user_version"))
}

/// Migrates `conn`, the store at `path`, forward through `migrations`.
pub(crate) fn migrate_with(
    conn: &mut Connection,
    path: &Path,
    migrations: &[Migration],
) -> Result<Migrated> {
    let from = version(conn)?;
    let latest = migrations.last().map_or(0, |m| m.to);
    if from > latest {
        return Err(StoreError::TooNew {
            found: from,
            supported: latest,
        });
    }
    if from == latest {
        return Ok(Migrated {
            from,
            to: latest,
            backup: None,
        });
    }
    let backup = if from > 0 {
        Some(backup_before(conn, path, from)?)
    } else {
        None
    };
    let tx = conn.transaction()?;
    for m in migrations.iter().filter(|m| m.to > from) {
        tx.execute_batch(m.sql)?;
    }
    tx.pragma_update(None, "user_version", latest)?;
    tx.commit()?;
    tracing::info!(from, to = latest, "store migrated");
    Ok(Migrated {
        from,
        to: latest,
        backup,
    })
}

/// Writes the copy a migration leaves beside the store, named by the version
/// it holds (§AR-store.5).
fn backup_before(conn: &Connection, path: &Path, from: u32) -> Result<PathBuf> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "store.sqlite".to_owned());
    let dest = path.with_file_name(format!("{name}.v{from}.bak"));
    if dest.exists() {
        // A migration that failed after its copy left this one; it holds
        // the same version, so it is written again.
        std::fs::remove_file(&dest)?;
    }
    vacuum_into(conn, &dest)?;
    Ok(dest)
}

/// Writes a consistent copy of the open store to `dest` (§AR-store.5).
pub(crate) fn vacuum_into(conn: &Connection, dest: &Path) -> Result<()> {
    let dest = dest
        .to_str()
        .ok_or(StoreError::Corrupt("a backup path that is not UTF-8"))?;
    conn.execute("VACUUM INTO ?1", [dest])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const V5: &str = "ALTER TABLE cursor ADD COLUMN note TEXT;";

    fn steps() -> [Migration; 5] {
        [
            Migration { to: 1, sql: V1 },
            Migration { to: 2, sql: V2 },
            Migration { to: 3, sql: V3 },
            Migration { to: 4, sql: V4 },
            Migration { to: 5, sql: V5 },
        ]
    }

    #[test]
    fn a_store_migrates_forward_after_a_copy_beside_it() {
        // §AR-store.1: akoed migrates a version-1 store in one transaction,
        // keeping its rows, and §AR-store.5 writes a copy first.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.sqlite");
        let mut c = Connection::open(&path).unwrap();
        migrate_with(&mut c, &path, &steps()[..1]).unwrap();
        c.execute(
            "INSERT INTO cursor (name, value, updated_at) VALUES ('sync', 's1', 0)",
            [],
        )
        .unwrap();
        let m = migrate_with(&mut c, &path, &steps()).unwrap();
        assert_eq!((m.from, m.to), (1, 5));
        for (table, version) in [("mail_gone", 2), ("mail_dropped", 3)] {
            let rows: i64 = c
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(rows, 0, "version {version} adds the cache table {table}");
        }
        // §AR-store.4.1: version 4 adds the partial index the sweep of gone marks reads.
        let index: String = c
            .query_row(
                "SELECT tbl_name FROM sqlite_master WHERE name = 'observed_unsearchable'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(index, "observed");
        let backup = m.backup.unwrap();
        assert!(backup.ends_with("store.sqlite.v1.bak"));
        let kept: String = c
            .query_row("SELECT value FROM cursor", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, "s1");
        let copy = Connection::open(&backup).unwrap();
        assert_eq!(version(&copy).unwrap(), 1);
    }

    #[test]
    fn a_newer_store_is_refused() {
        // §AR-store.1's example: akoed 0.2 refuses a version-3 store.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.sqlite");
        let mut c = Connection::open(&path).unwrap();
        migrate_with(&mut c, &path, &steps()[..3]).unwrap();
        let e = migrate_with(&mut c, &path, &steps()[..1]).unwrap_err();
        assert_eq!(e.to_string(), "store version 3 is newer than this akoe");
        assert_eq!(version(&c).unwrap(), 3);
    }

    #[test]
    fn a_new_file_takes_the_whole_schema_without_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.sqlite");
        let mut c = Connection::open(&path).unwrap();
        let m = migrate_with(&mut c, &path, MIGRATIONS).unwrap();
        assert_eq!((m.from, m.to, m.backup), (0, SCHEMA_VERSION, None));
        let again = migrate_with(&mut c, &path, MIGRATIONS).unwrap();
        assert_eq!(again.from, SCHEMA_VERSION);
    }
}
