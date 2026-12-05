//! The `account` row and the adapter cursors (§AR-store.2).
//!
//! The row holds the internal UUID, the verified remote identity and the
//! identity epoch (§FS-names.4), the expiry of a session or grant where the
//! network states one (§FS-privacy.1), and a restore's marks (§AR-store.5). A
//! reported issued id is derived from a conversation's key and the epoch, so a
//! reset moves every reported id and keeps every key (§FS-names.4.3).

use akoe_model::{AccountUuid, CalendarDate, IdentityEpoch, PersonId, Timestamp};
use rusqlite::OptionalExtension;

use crate::codec::{S, T, ot, u};
use crate::error::{Result, StoreError};
use crate::store::Tx;

/// The account row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRecord {
    /// The internal UUID a reply descriptor carries (§AR-forge.4).
    pub uuid: AccountUuid,
    /// The verified remote identity, once paired.
    pub identity: Option<PersonId>,
    /// The identity epoch.
    pub epoch: IdentityEpoch,
    /// When the session or grant expires, where the network states it.
    pub grant_expires_at: Option<Timestamp>,
    /// In a backup copy: when the copy was taken (§AR-store.5).
    pub copied_at: Option<Timestamp>,
    /// The restore this store came from, if it was restored from a copy.
    pub restore: Option<RestoreRecord>,
}

/// A restore's marks: when, from which copy, and when a person released it
/// (§AR-store.5, §FS-record.2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreRecord {
    /// When the copy was put in place.
    pub restored_at: Timestamp,
    /// The copy's date.
    pub copy: CalendarDate,
    /// When a person ran `akoe release-restore`.
    pub released_at: Option<Timestamp>,
}

impl RestoreRecord {
    /// Whether the restore still holds every new send `unknown`
    /// (§AR-ledger.2 step 2).
    pub fn holds(&self) -> bool {
        self.released_at.is_none()
    }
}

/// What a pairing's verified identity is to the store (§FS-names.4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityCheck {
    /// The store had none; it is recorded now.
    First,
    /// The same identity; the namespace is kept.
    Same,
    /// Another identity: its history must not be shown as this one's, so the
    /// caller starts a new store.
    Different,
}

impl Tx<'_> {
    /// The account row.
    pub fn account(&self) -> Result<AccountRecord> {
        let row = self.conn().query_row(
            "SELECT uuid, identity, epoch, grant_expires_at, copied_at,
                    restored_at, restored_copy, released_at
             FROM account WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get::<_, S<AccountUuid>>(0)?.0,
                    r.get::<_, Option<S<PersonId>>>(1)?.map(|s| s.0),
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<T>>(3)?.map(|t| t.0),
                    r.get::<_, Option<T>>(4)?.map(|t| t.0),
                    r.get::<_, Option<T>>(5)?.map(|t| t.0),
                    r.get::<_, Option<S<CalendarDate>>>(6)?.map(|s| s.0),
                    r.get::<_, Option<T>>(7)?.map(|t| t.0),
                ))
            },
        )?;
        let (uuid, identity, epoch, grant_expires_at, copied_at, restored, copy, released) = row;
        let epoch = u32::try_from(epoch)
            .ok()
            .and_then(IdentityEpoch::new)
            .ok_or(StoreError::Corrupt("account.epoch"))?;
        let restore = match (restored, copy) {
            (Some(restored_at), Some(copy)) => Some(RestoreRecord {
                restored_at,
                copy,
                released_at: released,
            }),
            _ => None,
        };
        Ok(AccountRecord {
            uuid,
            identity,
            epoch,
            grant_expires_at,
            copied_at,
            restore,
        })
    }

    /// The current identity epoch.
    pub fn epoch(&self) -> Result<IdentityEpoch> {
        Ok(self.account()?.epoch)
    }

    /// Checks a pairing's verified identity against the one recorded, and
    /// records it if the store had none (§FS-names.4.1).
    pub fn verify_identity(&self, identity: &PersonId) -> Result<IdentityCheck> {
        match self.account()?.identity {
            None => {
                self.conn().execute(
                    "UPDATE account SET identity = ?1 WHERE id = 1",
                    [S(identity)],
                )?;
                Ok(IdentityCheck::First)
            }
            Some(known) if &known == identity => Ok(IdentityCheck::Same),
            Some(_) => Ok(IdentityCheck::Different),
        }
    }

    /// Records when the session or grant expires, as the network or the grant
    /// states it; `None` where it states none (§FS-privacy.1).
    pub fn set_grant_expiry(&self, at: Option<Timestamp>) -> Result<()> {
        self.conn().execute(
            "UPDATE account SET grant_expires_at = ?1 WHERE id = 1",
            [ot(at)],
        )?;
        Ok(())
    }

    /// Moves the identity epoch, which changes every reported issued id and
    /// leaves every key, alias, ordinal and operation as it was
    /// (§FS-names.4.3, §FS-sending.10.2).
    pub fn reset_identity(&self) -> Result<IdentityEpoch> {
        self.conn()
            .execute("UPDATE account SET epoch = epoch + 1 WHERE id = 1", [])?;
        self.epoch()
    }

    /// Marks the store restored from a copy of `copy`'s date (§AR-store.5).
    pub(crate) fn mark_restored(&self, at: Timestamp, copy: CalendarDate) -> Result<()> {
        self.conn().execute(
            "UPDATE account SET restored_at = ?1, restored_copy = ?2, released_at = NULL,
                                copied_at = NULL
             WHERE id = 1",
            rusqlite::params![T(at), S(copy)],
        )?;
        Ok(())
    }

    /// Records a person's `release-restore`; false when no restore held
    /// (§AR-store.5).
    pub fn release_restore(&self, at: Timestamp) -> Result<bool> {
        let n = self.conn().execute(
            "UPDATE account SET released_at = ?1
             WHERE id = 1 AND restored_at IS NOT NULL AND released_at IS NULL",
            [T(at)],
        )?;
        Ok(n == 1)
    }

    /// The restore that still holds every new send, if any (§AR-ledger.2).
    pub fn restore_hold(&self) -> Result<Option<RestoreRecord>> {
        Ok(self.account()?.restore.filter(RestoreRecord::holds))
    }

    /// The account's observation sequence: `wait`'s cursor (§AR-rpc.2).
    pub fn sequence(&self) -> Result<u64> {
        let s: i64 = self
            .conn()
            .query_row("SELECT seq FROM account WHERE id = 1", [], |r| r.get(0))?;
        Ok(u(s))
    }

    /// An adapter cursor, such as a keeper's committed frontier or Matrix's
    /// sync token (§AR-store.2).
    pub fn cursor(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM cursor WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Sets an adapter cursor, in the transaction that records what it covers
    /// (§FS-record.2.1).
    pub fn set_cursor(&self, name: &str, value: &str, at: Timestamp) -> Result<()> {
        self.conn().execute(
            "INSERT INTO cursor (name, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (name) DO UPDATE SET value = ?2, updated_at = ?3",
            rusqlite::params![name, value, T(at)],
        )?;
        Ok(())
    }
}
