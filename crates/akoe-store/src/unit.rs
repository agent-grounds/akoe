//! The `unit` table: what a source reports of a conversation, opened, sealed
//! and retired (§AR-store.2.1).
//!
//! A native thread has exactly one unit, which never seals. A stream numbers
//! its units from 1, episodes and exchanges in one sequence, never reusing an
//! ordinal; a partial unique index allows one unsealed unit per conversation.
//! A stream unit records the scope and attention mode it opened under, its
//! title when it opened, and its seal; any unit records its retirement.

use akoe_model::scope::AttentionMode;
use akoe_model::unit::{Retirement, Seal, UnitKind};
use akoe_model::{ConversationKey, ScopeName, Timestamp};
use rusqlite::{ErrorCode, params};

use crate::codec::{S, T, W, i, u};
use crate::error::{Missing, Result, StoreError};
use crate::observed::ObservedId;
use crate::store::Tx;

/// A unit's internal key; its reported id is its conversation's, or
/// `<stream>~<n>` (§FS-names.1.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitId(pub u64);

/// A unit of a stream to open, as the cutter decided (§AR-crates.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewUnit {
    /// An episode or an exchange.
    pub kind: UnitKind,
    /// When it opened.
    pub opened_at: Timestamp,
    /// The scope it is reported under, for a split account.
    pub scope: Option<ScopeName>,
    /// The attention mode its room was read in; none for a direct
    /// conversation, which has no mode.
    pub mode: Option<AttentionMode>,
    /// Its title, fixed when it opens (§FS-interfaces.3.4).
    pub title: Option<String>,
    /// The message the title was taken from, whose edit or deletion rewrites
    /// it.
    pub title_from: Option<ObservedId>,
}

/// Whether `e` is a unique index's refusal.
pub(crate) fn is_unique_violation(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::ConstraintViolation)
}

impl Tx<'_> {
    /// Inserts a native thread's one unit.
    pub(crate) fn insert_thread_unit(&self, key: ConversationKey, at: Timestamp) -> Result<UnitId> {
        self.conn().execute(
            "INSERT INTO unit (conversation, ordinal, kind, opened_at, updated_at)
             VALUES (?1, 1, 'thread', ?2, NULL)",
            params![i(key.0), T(at)],
        )?;
        Ok(UnitId(u(self.conn().last_insert_rowid())))
    }

    /// Opens the next unit of a stream: its ordinal is one past the last, and
    /// it is refused while the stream has an unsealed unit (§AR-store.2.1).
    pub fn open_unit(&self, key: ConversationKey, unit: &NewUnit) -> Result<UnitId> {
        if unit.kind == UnitKind::Thread {
            return Err(StoreError::Conflict(
                "a thread's unit is made with its conversation",
            ));
        }
        let rec = self.conversation_known(key)?;
        if !matches!(rec.venue, crate::ConversationVenue::Stream(_)) {
            return Err(StoreError::Conflict("only a stream is cut into units"));
        }
        let r = self.conn().execute(
            "INSERT INTO unit (conversation, ordinal, kind, opened_at, scope, mode, title,
                               title_from)
             VALUES (?1, (SELECT COALESCE(MAX(ordinal), 0) + 1 FROM unit WHERE conversation = ?1),
                     ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                i(key.0),
                W(unit.kind),
                T(unit.opened_at),
                unit.scope.as_ref().map(S),
                unit.mode.map(W),
                unit.title,
                unit.title_from.map(|o| i(o.0)),
            ],
        );
        match r {
            Ok(_) => Ok(UnitId(u(self.conn().last_insert_rowid()))),
            Err(e) if is_unique_violation(&e) => {
                Err(StoreError::Conflict("a stream has one unsealed unit"))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Seals a stream's unit: `closed` by the close rule, or `mode` or
    /// `scope` by force (§AR-store.2.1). A sealed unit takes no member.
    pub fn seal_unit(&self, unit: UnitId, seal: Seal) -> Result<()> {
        let n = self.conn().execute(
            "UPDATE unit SET sealed_at = ?1, seal_reason = ?2
             WHERE id = ?3 AND sealed_at IS NULL AND kind != 'thread'",
            params![T(seal.at), W(seal.reason), i(unit.0)],
        )?;
        if n == 1 {
            Ok(())
        } else {
            self.unit_known(unit)?;
            Err(StoreError::Conflict(
                "only an unsealed unit of a stream seals",
            ))
        }
    }

    /// The stream's unsealed unit, if one is open.
    pub fn open_unit_of(&self, key: ConversationKey) -> Result<Option<UnitId>> {
        self.unit_where("conversation = ?1 AND sealed_at IS NULL", key)
    }

    /// The conversation's newest unit: a thread's one unit, or a stream's
    /// highest ordinal, which alone carries a live descriptor (§AR-forge.4).
    pub fn newest_unit(&self, key: ConversationKey) -> Result<Option<UnitId>> {
        self.unit_where("conversation = ?1 ORDER BY ordinal DESC", key)
    }

    fn unit_where(&self, clause: &str, key: ConversationKey) -> Result<Option<UnitId>> {
        let sql = format!("SELECT id FROM unit WHERE {clause} LIMIT 1");
        let mut st = self.conn().prepare_cached(&sql)?;
        let mut rows = st.query([i(key.0)])?;
        Ok(match rows.next()? {
            Some(r) => Some(UnitId(u(r.get(0)?))),
            None => None,
        })
    }

    /// Records a person's retirement of a unit, with the conversation's
    /// generation at that moment (§FS-record.4.1, §AR-store.2.1).
    pub fn retire_unit(&self, unit: UnitId, by_uid: u32, at: Timestamp) -> Result<Retirement> {
        let key = self.unit_conversation(unit)?;
        let generation = self.generation(key)?;
        let seq = self.sequence()?;
        self.conn().execute(
            "UPDATE unit SET retired_at = ?1, retired_by = ?2, retired_generation = ?3,
                             retired_seq = ?4
             WHERE id = ?5",
            params![T(at), by_uid, i(generation.0), i(seq), i(unit.0)],
        )?;
        tracing::info!(conv = key.0, unit = unit.0, "unit retired");
        Ok(Retirement {
            at,
            by_uid,
            generation,
        })
    }

    /// Rewrites a unit's title, as when a revision or a tombstone lands on the
    /// message it was taken from (§AR-store.2.1).
    pub fn set_title(&self, unit: UnitId, title: Option<&str>) -> Result<()> {
        let n = self.conn().execute(
            "UPDATE unit SET title = ?1 WHERE id = ?2",
            params![title, i(unit.0)],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(Missing::Unit));
        }
        Ok(())
    }

    /// The units whose title was taken from `message`.
    pub fn units_titled_from(&self, message: ObservedId) -> Result<Vec<UnitId>> {
        let mut st = self
            .conn()
            .prepare_cached("SELECT id FROM unit WHERE title_from = ?1 ORDER BY id")?;
        let ids = st
            .query_map([i(message.0)], |r| r.get::<_, i64>(0))?
            .map(|r| r.map(|n| UnitId(u(n))))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }

    /// The conversation a unit belongs to.
    pub fn unit_conversation(&self, unit: UnitId) -> Result<ConversationKey> {
        let mut st = self
            .conn()
            .prepare_cached("SELECT conversation FROM unit WHERE id = ?1")?;
        let mut rows = st.query([i(unit.0)])?;
        match rows.next()? {
            Some(r) => Ok(ConversationKey(u(r.get(0)?))),
            None => Err(StoreError::NotFound(Missing::Unit)),
        }
    }

    /// The thread units of `key`'s merge set, or the unit itself on a stream:
    /// the units whose members one row reports (§AR-store.2).
    pub(crate) fn unit_group(&self, unit: UnitId) -> Result<Vec<UnitId>> {
        let mut st = self.conn().prepare_cached(
            "SELECT g.id FROM unit x
             JOIN conversation cx ON cx.key = x.conversation
             JOIN conversation cg ON cg.canonical = cx.canonical
             JOIN unit g ON g.conversation = cg.key AND g.kind = 'thread'
             WHERE x.id = ?1 AND x.kind = 'thread'
             UNION SELECT ?1 ORDER BY 1",
        )?;
        let ids = st
            .query_map([i(unit.0)], |r| r.get::<_, i64>(0))?
            .map(|r| r.map(|n| UnitId(u(n))))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }

    /// A unit's members' membership changed or one of them was revised:
    /// moves its `updated_at` to `at` if later (§AR-store.2.1).
    pub(crate) fn touch_unit(&self, unit: UnitId, at: Timestamp) -> Result<()> {
        self.conn().execute(
            "UPDATE unit SET updated_at = MAX(COALESCE(updated_at, ?1), ?1) WHERE id = ?2",
            params![T(at), i(unit.0)],
        )?;
        Ok(())
    }
}

/// An `IN (…)` list of unit keys, which are integers the store issued.
pub(crate) fn in_list(units: &[UnitId]) -> String {
    let parts: Vec<String> = units.iter().map(|u| u.0.to_string()).collect();
    format!("({})", parts.join(","))
}
