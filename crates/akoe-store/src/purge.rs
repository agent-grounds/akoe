//! Purge: a person's deliberate deletion of a retired unit's words
//! (§AR-store.5, §FS-record.4.2).
//!
//! It refuses unless the unit is retired, its conversation has no `unknown`
//! operation without a finding, and no operation whose frozen bytes it would
//! delete is still being sent or still owes a follow-up. It deletes the words of the unit's messages,
//! leaving a hash of each message's newest words in its cache row, the unit's
//! title, and the payload and frozen bytes of each operation the unit's row
//! records. It keeps the rows, the ids, the memberships and every identity
//! hash, so an identical request is still found.

use akoe_model::message::Attachments;
use akoe_model::{OperationNumber, OperationState, Timestamp};
use rusqlite::params;
use sha2::{Digest, Sha256};

use crate::codec::{J, T, i};
use crate::error::{PurgeRefusal, Result, StoreError};
use crate::observed::ObservedId;
use crate::store::Tx;
use crate::unit::{UnitId, in_list};

/// What a purge deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Purged {
    /// The unit purged.
    pub unit: UnitId,
    /// How many messages' words it deleted.
    pub messages: u32,
    /// The operations whose payload and frozen bytes it deleted.
    pub operations: Vec<OperationNumber>,
}

impl Tx<'_> {
    /// Purges a retired unit's words (§AR-store.5).
    pub fn purge_unit(&self, unit: UnitId, at: Timestamp) -> Result<Purged> {
        let rec = self.unit_known(unit)?;
        if !rec.retired {
            return Err(StoreError::PurgeRefused(PurgeRefusal::NotRetired));
        }
        if let Some(op) = self.unresolved_in(rec.conversation)? {
            return Err(StoreError::PurgeRefused(PurgeRefusal::Unknown(op)));
        }
        let group = self.unit_group(unit)?;
        let list = in_list(&group);
        let ops = self.operations_where(&format!("unit IN {list}"), [])?;
        for op in &ops {
            // An attempt runs off the actor; once accepted, it owes the Sent
            // filing these bytes are for (§AR-store.5.1).
            if matches!(
                op.state,
                OperationState::Admitted | OperationState::Attempting
            ) {
                return Err(StoreError::PurgeRefused(PurgeRefusal::InFlight(op.number)));
            }
            if op.frozen.is_some()
                && self
                    .follow_ups_of(op.number)?
                    .iter()
                    .any(|f| f.done_at.is_none())
            {
                return Err(StoreError::PurgeRefused(PurgeRefusal::FollowUpPending(
                    op.number,
                )));
            }
        }
        let members = self.members(unit)?;
        for m in &members {
            self.forget_words(m.id, m.words.as_deref())?;
        }
        self.conn().execute(
            "UPDATE unit SET title = NULL, purged_at = ?1 WHERE id = ?2",
            params![T(at), i(unit.0)],
        )?;
        let mut operations = Vec::new();
        for op in ops {
            self.conn().execute(
                "UPDATE operation SET payload = NULL, frozen = NULL, identity = NULL,
                                      purged_at = ?1
                 WHERE number = ?2",
                params![T(at), i(op.number.0)],
            )?;
            operations.push(op.number);
        }
        tracing::info!(
            conv = rec.conversation.0,
            unit = unit.0,
            messages = members.len(),
            ops = operations.len(),
            "unit purged"
        );
        Ok(Purged {
            unit,
            messages: u32::try_from(members.len()).unwrap_or(u32::MAX),
            operations,
        })
    }

    /// The first `unknown` operation with no finding on `key`'s set.
    fn unresolved_in(&self, key: akoe_model::ConversationKey) -> Result<Option<OperationNumber>> {
        Ok(self
            .operations_of(key)?
            .into_iter()
            .find(|op| op.state.asks_for_a_person(op.found()))
            .map(|op| op.number))
    }

    /// Deletes a message's words from `observed`, `revision` and the chat
    /// cache, leaving in its cache row the hash of its newest words.
    fn forget_words(&self, message: ObservedId, newest: Option<&str>) -> Result<()> {
        self.conn().execute(
            "UPDATE observed SET words = NULL, attachments = NULL WHERE id = ?1",
            [i(message.0)],
        )?;
        self.conn().execute(
            "UPDATE revision SET words = NULL WHERE observed = ?1",
            [i(message.0)],
        )?;
        let hash = newest.map(|w| Sha256::digest(w.as_bytes()).to_vec());
        self.conn().execute(
            "UPDATE chat_cache SET words = NULL, attachments = NULL,
                                   words_hash = COALESCE(?1, words_hash)
             WHERE observed = ?2",
            params![hash, i(message.0)],
        )?;
        Ok(())
    }

    /// Puts a message's words and files in the chat cache, on a network read
    /// from its history (§AR-store.4).
    pub fn put_chat_cache(
        &self,
        message: ObservedId,
        words: Option<&str>,
        attachments: &Attachments,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO chat_cache (observed, words, attachments) VALUES (?1, ?2, ?3)
             ON CONFLICT (observed) DO UPDATE SET words = ?2, attachments = ?3",
            params![i(message.0), words, J(attachments)],
        )?;
        Ok(())
    }

    /// The hash of a purged message's newest words, which its cache row keeps
    /// (§AR-networks.5).
    pub fn purged_words_hash(&self, message: ObservedId) -> Result<Option<[u8; 32]>> {
        let hash: Option<Option<Vec<u8>>> =
            rusqlite::OptionalExtension::optional(self.conn().query_row(
                "SELECT words_hash FROM chat_cache WHERE observed = ?1",
                [i(message.0)],
                |r| r.get(0),
            ))?;
        Ok(hash.flatten().and_then(|h| h.try_into().ok()))
    }
}
