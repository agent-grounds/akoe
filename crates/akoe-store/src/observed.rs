//! Recording what was observed: messages, memberships, revisions, tombstones,
//! reactions and tasks (§AR-store.2, §AR-store.2.1).
//!
//! Whether a message advances its conversation's generation is the ledger's
//! rule, `akoe_ledger::generation` (§AR-ledger.5, §AR-crates.1): the store
//! records the generation the ledger advanced the conversation to, in the same
//! transaction, and decides none itself, so one place counts each message once
//! (§AR-ledger.5.1). A membership is written once and never changed or
//! cleared, and a sealed unit takes no new member.

use akoe_model::message::{ObservedMessage, Reaction, TaskState};
use akoe_model::{ConversationKey, Generation, NativeId, OperationNumber, PersonId, UnitKind};
use rusqlite::{OptionalExtension, params};

use crate::codec::{J, S, T, W, i, ot, u};
use crate::conversation::ConversationVenue;
use crate::error::{Missing, Result, StoreError};
use crate::store::Tx;
use crate::unit::UnitId;

/// An `observed` row's internal key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObservedId(pub u64);

/// A message to record, with what the actor decided about it.
#[derive(Debug, Clone, Copy)]
pub struct NewMessage<'a> {
    /// The message as the adapter reported it.
    pub message: &'a ObservedMessage,
    /// Whether one of the owner's identities wrote it (§FS-names.4.2).
    pub mine: bool,
    /// Whether it natively addresses the owner: a mention of one of the
    /// owner's identities, or a reply to or quote of one of the owner's
    /// messages (§AR-store.2).
    pub addresses_owner: bool,
    /// Whether its words are record here: true on a kept network, false on
    /// mail, which keeps none (§AR-store.4).
    pub keep_words: bool,
}

/// What recording a message did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorded {
    /// Its row.
    pub id: ObservedId,
    /// False when the record already held it, which advances nothing.
    pub new: bool,
    /// The generation it recorded, the one the ledger advanced its
    /// conversation to; none where it advanced nothing (§AR-ledger.5).
    pub generation: Option<Generation>,
    /// The operation it was correlated with by native id, if any.
    pub operation: Option<OperationNumber>,
}

impl Tx<'_> {
    /// Records a message of `key` and, where the cutter gave it one, its unit,
    /// in the transaction that records the read or the keeper's event
    /// (§AR-overview.4.1). A thread's message goes to its merge set's
    /// canonical conversation, whose unit reports both rows (§AR-store.2).
    ///
    /// `generation` is what the ledger's rule advanced the conversation to for
    /// this message, in this transaction, or none where it advanced nothing
    /// (§AR-ledger.5); the row records it as given. A message the record
    /// already holds records nothing, and refuses a generation. The message is
    /// linked to the operation whose native id it carries, if any.
    pub fn record_message(
        &self,
        key: ConversationKey,
        unit: Option<UnitId>,
        m: &NewMessage<'_>,
        generation: Option<Generation>,
    ) -> Result<Recorded> {
        let (key, unit) = self.placement(key, unit)?;
        if let Some((id, operation)) = self.held(key, &m.message.native_id)? {
            if generation.is_some() {
                return Err(StoreError::Conflict(
                    "a message already recorded advances nothing",
                ));
            }
            return Ok(Recorded {
                id,
                new: false,
                generation: None,
                operation,
            });
        }
        if let Some(g) = generation
            && self.generation(key)? != g
        {
            return Err(StoreError::Conflict(
                "a message records the generation it advanced its conversation to",
            ));
        }
        let operation = self.correlated(key, &m.message.native_id)?;
        let id = self.insert_observed(key, unit, m, generation, operation)?;
        Ok(Recorded {
            id,
            new: true,
            generation,
            operation,
        })
    }

    /// Records Akoe's own accepted chat message in the Record transaction,
    /// under the native id the network returned or Akoe assigned, with no
    /// generation: the acceptance advanced it (§AR-ledger.3).
    pub fn record_accepted_message(
        &self,
        operation: OperationNumber,
        key: ConversationKey,
        unit: Option<UnitId>,
        m: &NewMessage<'_>,
    ) -> Result<Recorded> {
        let (key, unit) = self.placement(key, unit)?;
        if let Some((id, linked)) = self.held(key, &m.message.native_id)? {
            if linked.is_none() {
                self.conn().execute(
                    "UPDATE observed SET operation = ?1 WHERE id = ?2",
                    params![i(operation.0), i(id.0)],
                )?;
            }
            return Ok(Recorded {
                id,
                new: false,
                generation: None,
                operation: Some(operation),
            });
        }
        let id = self.insert_observed(key, unit, m, None, Some(operation))?;
        Ok(Recorded {
            id,
            new: true,
            generation: None,
            operation: Some(operation),
        })
    }

    /// Gives a recorded message its unit: once, never changed or cleared,
    /// and only to an unsealed unit of its conversation (§AR-store.2.1).
    pub fn join_unit(&self, message: ObservedId, unit: UnitId) -> Result<()> {
        let (key, current, at): (i64, Option<i64>, T) = self
            .conn()
            .query_row(
                "SELECT conversation, unit, COALESCE(received_at, sent_at)
                 FROM observed WHERE id = ?1",
                [i(message.0)],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound(Missing::Message))?;
        match current {
            Some(c) if u(c) == unit.0 => return Ok(()),
            Some(_) => return Err(StoreError::Conflict("a message joins one unit, once")),
            None => {}
        }
        self.check_joinable(ConversationKey(u(key)), unit)?;
        self.conn().execute(
            "UPDATE observed SET unit = ?1 WHERE id = ?2 AND unit IS NULL",
            params![i(unit.0), i(message.0)],
        )?;
        self.touch_unit(unit, at.0)
    }

    /// The row of the message `native` in `key`'s merge set, if recorded.
    pub fn observed_id(
        &self,
        key: ConversationKey,
        native: &NativeId,
    ) -> Result<Option<ObservedId>> {
        Ok(self.held(key, native)?.map(|(id, _)| id))
    }

    /// Records a native task's new state on a message (§AR-store.2).
    pub fn set_task(
        &self,
        key: ConversationKey,
        native: &NativeId,
        state: TaskState,
    ) -> Result<bool> {
        let Some((id, _)) = self.held(key, native)? else {
            return Ok(false);
        };
        self.conn().execute(
            "UPDATE observed SET task = ?1 WHERE id = ?2",
            params![W(state), i(id.0)],
        )?;
        Ok(true)
    }

    /// Records a reaction added or removed; true when it changed the record.
    /// It advances no generation (§AR-ledger.5).
    pub fn record_reaction(&self, key: ConversationKey, r: &Reaction, mine: bool) -> Result<bool> {
        let Some((id, _)) = self.held(key, &r.on)? else {
            return Ok(false);
        };
        let seq = self.next_seq()?;
        let n = if r.added {
            self.conn().execute(
                "INSERT INTO reaction (observed, emoji, person, mine, added_at, seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (observed, emoji, person) DO UPDATE
                 SET added_at = ?5, removed_at = NULL, mine = ?4, seq = ?6
                 WHERE removed_at IS NOT NULL",
                params![i(id.0), r.emoji, S(&r.author), mine, T(r.at), seq],
            )?
        } else {
            self.conn().execute(
                "UPDATE reaction SET removed_at = ?1, seq = ?2
                 WHERE observed = ?3 AND emoji = ?4 AND person = ?5 AND removed_at IS NULL",
                params![T(r.at), seq, i(id.0), r.emoji, S(&r.author)],
            )?
        };
        Ok(n == 1)
    }

    /// Where a thread's message is recorded: under its set's canonical
    /// conversation and that conversation's thread unit (§AR-store.2).
    fn placement(
        &self,
        key: ConversationKey,
        unit: Option<UnitId>,
    ) -> Result<(ConversationKey, Option<UnitId>)> {
        let conv = self.conversation_known(key)?;
        if matches!(conv.venue, ConversationVenue::Stream(_)) {
            return Ok((key, unit));
        }
        let unit = match unit {
            Some(_) => self.newest_unit(conv.canonical)?,
            None => None,
        };
        Ok((conv.canonical, unit))
    }

    /// The row of `native` in `key`'s merge set, and the operation it is
    /// correlated with.
    pub(crate) fn held(
        &self,
        key: ConversationKey,
        native: &NativeId,
    ) -> Result<Option<(ObservedId, Option<OperationNumber>)>> {
        let sql = format!(
            "SELECT id, operation FROM observed WHERE native_id = ?1 AND conversation IN {}",
            self.set_list(key)?
        );
        let row: Option<(i64, Option<i64>)> = self
            .conn()
            .query_row(&sql, [S(native)], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(row.map(|(id, op)| (ObservedId(u(id)), op.map(|o| OperationNumber(u(o))))))
    }

    /// The operation of `key`'s set whose assigned or returned native id is
    /// `native`: the message is that operation's (§AR-ledger.5).
    pub fn correlated(
        &self,
        key: ConversationKey,
        native: &NativeId,
    ) -> Result<Option<OperationNumber>> {
        let sql = format!(
            "SELECT number FROM operation
             WHERE (native_id = ?1 OR network_id = ?1) AND conversation IN {}
             ORDER BY number DESC LIMIT 1",
            self.set_list(key)?
        );
        let row: Option<i64> = self
            .conn()
            .query_row(&sql, [S(native)], |r| r.get(0))
            .optional()?;
        Ok(row.map(|n| OperationNumber(u(n))))
    }

    /// An `IN (…)` list of `key`'s merge set.
    pub(crate) fn set_list(&self, key: ConversationKey) -> Result<String> {
        let keys: Vec<String> = self
            .set_members(key)?
            .iter()
            .map(|k| k.0.to_string())
            .collect();
        Ok(format!("({})", keys.join(",")))
    }

    fn check_joinable(&self, key: ConversationKey, unit: UnitId) -> Result<()> {
        let (conv, kind, sealed): (i64, W<UnitKind>, bool) = self
            .conn()
            .query_row(
                "SELECT conversation, kind, sealed_at IS NOT NULL FROM unit WHERE id = ?1",
                [i(unit.0)],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound(Missing::Unit))?;
        let conv = ConversationKey(u(conv));
        let own = conv == key
            || (kind.0 == UnitKind::Thread && self.canonical(conv)? == self.canonical(key)?);
        if !own {
            return Err(StoreError::Conflict(
                "a message joins a unit of its own conversation",
            ));
        }
        if sealed {
            return Err(StoreError::Conflict("a sealed unit takes no new member"));
        }
        Ok(())
    }

    fn insert_observed(
        &self,
        key: ConversationKey,
        unit: Option<UnitId>,
        m: &NewMessage<'_>,
        generation: Option<Generation>,
        operation: Option<OperationNumber>,
    ) -> Result<ObservedId> {
        if let Some(unit) = unit {
            self.check_joinable(key, unit)?;
        }
        let msg = m.message;
        let seq = self.next_seq()?;
        self.conn().execute(
            "INSERT INTO observed (seq, conversation, unit, native_id, author, author_name, mine,
                                   addresses_owner, task, sent_at, received_at, generation,
                                   operation, words, attachments)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                seq,
                i(key.0),
                unit.map(|u| i(u.0)),
                S(&msg.native_id),
                S(&msg.author),
                msg.author_name,
                m.mine,
                m.addresses_owner,
                msg.task.map(W),
                T(msg.sent_at),
                ot(msg.received_at),
                generation.map(|g| i(g.0)),
                operation.map(|o| i(o.0)),
                if m.keep_words {
                    msg.words.as_deref()
                } else {
                    None
                },
                m.keep_words.then_some(J(&msg.attachments)),
            ],
        )?;
        let id = ObservedId(u(self.conn().last_insert_rowid()));
        if let Some(unit) = unit {
            self.touch_unit(unit, msg.received_at.unwrap_or(msg.sent_at))?;
        }
        Ok(id)
    }

    /// The author of a recorded message, in the form first reported.
    pub fn message_author(&self, message: ObservedId) -> Result<PersonId> {
        self.conn()
            .query_row(
                "SELECT author FROM observed WHERE id = ?1",
                [i(message.0)],
                |r| r.get::<_, S<PersonId>>(0),
            )
            .optional()?
            .map(|s| s.0)
            .ok_or(StoreError::NotFound(Missing::Message))
    }
}
