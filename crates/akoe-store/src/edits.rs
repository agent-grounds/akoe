//! The `revision` and `tombstone` tables: an edit is a new revision of its
//! message, a deletion a tombstone (§AR-store.2, §FS-record.6.2).
//!
//! Each advances its conversation's generation once and records the
//! generation it advanced to (§AR-ledger.5), stays in its message's own unit
//! and moves that unit's `updated_at` (§FS-record.6.4). The words are stored
//! only where the network keeps none (§AR-store.4); a tombstone never holds
//! the deleted words.

use akoe_model::message::{Revision, Tombstone};
use akoe_model::{ConversationKey, Generation};
use rusqlite::{OptionalExtension, params};

use crate::codec::{T, i, u, u32_of};
use crate::error::Result;
use crate::observed::ObservedId;
use crate::store::Tx;
use crate::unit::UnitId;

/// What recording an edit or a deletion did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditRecorded {
    /// The message it changed.
    pub message: ObservedId,
    /// The message's revision number after it: 2 for the first edit; for a
    /// tombstone, the revision it was deleted at.
    pub revision: u32,
    /// The generation it advanced its conversation to.
    pub generation: Generation,
    /// The unit that holds the message, if any.
    pub unit: Option<UnitId>,
}

impl Tx<'_> {
    /// Records an edit of a recorded message as its next revision. An edit
    /// of a message the record lacks, or one already recorded at the same
    /// time, records nothing and answers `None`.
    pub fn record_revision(
        &self,
        key: ConversationKey,
        rev: &Revision,
        keep_words: bool,
    ) -> Result<Option<EditRecorded>> {
        let Some((message, _)) = self.held(key, &rev.message)? else {
            return Ok(None);
        };
        let already: bool = self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM revision WHERE observed = ?1 AND at = ?2)",
            params![i(message.0), T(rev.at)],
            |r| r.get(0),
        )?;
        if already {
            return Ok(None);
        }
        let revision = self.revision_of(message)? + 1;
        let generation = self.advance(key)?;
        let seq = self.next_seq()?;
        self.conn().execute(
            "INSERT INTO revision (observed, number, words, at, generation, seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                i(message.0),
                revision,
                if keep_words {
                    rev.words.as_deref()
                } else {
                    None
                },
                T(rev.at),
                i(generation.0),
                seq
            ],
        )?;
        let unit = self.message_unit(message)?;
        if let Some(unit) = unit {
            self.touch_unit(unit, rev.at)?;
        }
        Ok(Some(EditRecorded {
            message,
            revision,
            generation,
            unit,
        }))
    }

    /// Records the deletion of a recorded message. A second deletion of the
    /// same message, or one the record lacks, records nothing.
    pub fn record_tombstone(
        &self,
        key: ConversationKey,
        t: &Tombstone,
    ) -> Result<Option<EditRecorded>> {
        let Some((message, _)) = self.held(key, &t.message)? else {
            return Ok(None);
        };
        let already: bool = self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM tombstone WHERE observed = ?1)",
            [i(message.0)],
            |r| r.get(0),
        )?;
        if already {
            return Ok(None);
        }
        let generation = self.advance(key)?;
        let seq = self.next_seq()?;
        self.conn().execute(
            "INSERT INTO tombstone (observed, at, deletion_text, generation, seq)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![i(message.0), T(t.at), t.deletion_text, i(generation.0), seq],
        )?;
        let unit = self.message_unit(message)?;
        if let Some(unit) = unit {
            self.touch_unit(unit, t.at)?;
        }
        Ok(Some(EditRecorded {
            message,
            revision: self.revision_of(message)?,
            generation,
            unit,
        }))
    }

    /// A message's revision number: 1 until its first edit.
    pub fn revision_of(&self, message: ObservedId) -> Result<u32> {
        let n: Option<i64> = self.conn().query_row(
            "SELECT MAX(number) FROM revision WHERE observed = ?1",
            [i(message.0)],
            |r| r.get(0),
        )?;
        Ok(n.map_or(1, u32_of))
    }

    /// The unit that holds a message, if one does.
    pub fn message_unit(&self, message: ObservedId) -> Result<Option<UnitId>> {
        let unit: Option<Option<i64>> = self
            .conn()
            .query_row(
                "SELECT unit FROM observed WHERE id = ?1",
                [i(message.0)],
                |r| r.get(0),
            )
            .optional()?;
        Ok(unit.flatten().map(|n| UnitId(u(n))))
    }
}
