//! The ledger's reads in admission: the lookup, and what the Blocked, Stale
//! and Used-generation steps find (§AR-ledger.2, §AR-store.3).
//!
//! Each reads every operation of the conversation's merge set, so a key of two
//! conversations a merge joined matches an operation recorded under either
//! (§AR-store.2). The Stale step names the first fact after the request's
//! generation, which records the generation it advanced to; a fact that
//! advanced nothing is never named.

use akoe_model::diagnosis::StaleCause;
use akoe_model::message::MESSAGE_DELETED;
use akoe_model::payload::{IdentityHash, Payload};
use akoe_model::{
    ConversationKey, Generation, NativeId, OperationNumber, PersonId, Timestamp, UnitKey,
};
use rusqlite::{OptionalExtension, params};

use crate::OperationRecord;
use crate::codec::{S, T, i, u};
use crate::conversation::ConversationVenue;
use crate::error::Result;
use crate::operation::{COLUMNS, record};
use crate::store::Tx;
use crate::unit::UnitId;

/// An operation that blocks its conversation (§FS-sending.5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blocker {
    /// The operation.
    pub operation: OperationNumber,
    /// Whether it is still in flight, rather than `unknown`.
    pub attempting: bool,
}

/// The fact that moved a conversation past a stale request's generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleFact {
    /// What the refusal names (§FS-sending.5.3).
    pub cause: StaleCause,
    /// The generation the fact advanced to.
    pub generation: Generation,
    /// For a message or an edit whose words the store does not keep, its
    /// native id, so the actor can read them after the transaction
    /// (§AR-ledger.2).
    pub message: Option<NativeId>,
    /// The native id of the message a message, an edit or a deletion names,
    /// whether or not its words are kept.
    pub native_id: Option<NativeId>,
}

enum Fact {
    Message(i64),
    Revision(i64),
    Tombstone(i64),
    Accepted(Box<OperationRecord>),
    Join(usize),
}

/// A stale fact's cause, the message whose words the actor may read, and the
/// native id of the message it names.
type Named = (StaleCause, Option<NativeId>, Option<NativeId>);

/// The columns a message, an edit or a deletion is named by.
struct Changed {
    author: PersonId,
    unit: Option<i64>,
    at: Timestamp,
    text: Option<String>,
    native: NativeId,
}

impl Tx<'_> {
    /// The lookup of a reply: the newest operation of the set at `generation`
    /// with the same identity (§AR-ledger.2 step 1).
    pub fn find_reply(
        &self,
        key: ConversationKey,
        generation: Generation,
        identity: &IdentityHash,
    ) -> Result<Option<OperationRecord>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM operation
             WHERE conversation IN {} AND generation = ?1 AND identity_hash = ?2
             ORDER BY number DESC LIMIT 1",
            self.set_list(key)?
        );
        let mut st = self.conn().prepare_cached(&sql)?;
        let mut rows = st.query(params![i(generation.0), identity.0.as_slice()])?;
        Ok(match rows.next()? {
            Some(r) => Some(record(r)?),
            None => None,
        })
    }

    /// The first operation of the set in flight, or `unknown` with no finding
    /// (§AR-ledger.2 step 4).
    pub fn blocker(&self, key: ConversationKey) -> Result<Option<Blocker>> {
        Ok(self
            .operations_of(key)?
            .into_iter()
            .find(|op| op.state.blocks(op.found()))
            .map(|op| Blocker {
                operation: op.number,
                attempting: op.state.outcome().is_none(),
            }))
    }

    /// The first operation of the set at `generation` with another identity
    /// that uses it (§AR-ledger.2 step 6).
    pub fn generation_used(
        &self,
        key: ConversationKey,
        generation: Generation,
        identity: &IdentityHash,
    ) -> Result<Option<OperationNumber>> {
        Ok(self
            .operations_of(key)?
            .into_iter()
            .find(|op| {
                op.generation == Some(generation)
                    && op.identity_hash != *identity
                    && op.state.uses_generation(op.found())
            })
            .map(|op| op.number))
    }

    /// What moved `key` past `generation`: none unless the set's generation
    /// is newer (§AR-ledger.2 step 5).
    pub fn stale_fact(
        &self,
        key: ConversationKey,
        generation: Generation,
    ) -> Result<Option<StaleFact>> {
        if self.generation(key)? <= generation {
            return Ok(None);
        }
        let lineage = self.lineage(key)?;
        let g = i(generation.0);
        let mut best: Option<(i64, Fact)> = None;
        let mut offer = |g_new: i64, fact: Fact| {
            if best.as_ref().is_none_or(|(b, _)| g_new < *b) {
                best = Some((g_new, fact));
            }
        };
        for (conv, since) in &lineage.since {
            let k = i(conv.0);
            let first = |sql: &str| -> Result<Option<(i64, i64)>> {
                Ok(self
                    .conn()
                    .query_row(sql, params![k, since, g], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?)
            };
            if let Some((fg, id)) = first(
                "SELECT generation, id FROM observed WHERE conversation = ?1 AND seq > ?2
                 AND generation > ?3 ORDER BY generation LIMIT 1",
            )? {
                offer(fg, Fact::Message(id));
            }
            if let Some((fg, id)) = first(
                "SELECT r.generation, r.id FROM revision r JOIN observed o ON o.id = r.observed
                 WHERE o.conversation = ?1 AND r.seq > ?2 AND r.generation > ?3
                 ORDER BY r.generation LIMIT 1",
            )? {
                offer(fg, Fact::Revision(id));
            }
            if let Some((fg, id)) = first(
                "SELECT t.generation, t.observed FROM tombstone t JOIN observed o ON o.id = t.observed
                 WHERE o.conversation = ?1 AND t.seq > ?2 AND t.generation > ?3
                 ORDER BY t.generation LIMIT 1",
            )? {
                offer(fg, Fact::Tombstone(id));
            }
            let clause = format!("conversation = {k} AND advanced_seq > {since} AND advanced > ?1");
            if let Some(op) = self
                .operations_where(&clause, [g])?
                .into_iter()
                .min_by_key(|o| o.advanced)
            {
                offer(
                    op.advanced.map_or(0, |a| i(a.0)),
                    Fact::Accepted(Box::new(op)),
                );
            }
        }
        for (n, join) in lineage.joins.iter().enumerate() {
            if join.generation > generation {
                offer(i(join.generation.0), Fact::Join(n));
            }
        }
        let Some((fg, fact)) = best else {
            return Ok(None);
        };
        let generation = Generation(u(fg));
        let (cause, message, native_id) = match fact {
            Fact::Message(id) => self.message_cause(id)?,
            Fact::Revision(id) => self.revision_cause(id)?,
            Fact::Tombstone(id) => {
                let (cause, native) = self.tombstone_cause(id)?;
                (cause, None, Some(native))
            }
            Fact::Accepted(op) => (accepted_cause(*op), None, None),
            Fact::Join(n) => {
                let join = &lineage.joins[n];
                let other = self.conversation_known(join.named)?.reported;
                (
                    StaleCause::Merge {
                        other,
                        found_at: join.found_at,
                    },
                    None,
                    None,
                )
            }
        };
        Ok(Some(StaleFact {
            cause,
            generation,
            message,
            native_id,
        }))
    }

    fn message_cause(&self, id: i64) -> Result<Named> {
        let c = self.changed(
            "SELECT o.author, o.unit, o.sent_at, COALESCE(o.words, c.words), o.native_id
             FROM observed o LEFT JOIN chat_cache c ON c.observed = o.id WHERE o.id = ?1",
            id,
        )?;
        let message = c.text.is_none().then(|| c.native.clone());
        let cause = StaleCause::Message {
            author: c.author,
            unit: self.stream_unit_key(c.unit)?,
            at: c.at,
            words: c.text,
        };
        Ok((cause, message, Some(c.native)))
    }

    fn revision_cause(&self, id: i64) -> Result<Named> {
        let c = self.changed(
            "SELECT o.author, o.unit, r.at, r.words, o.native_id
             FROM revision r JOIN observed o ON o.id = r.observed WHERE r.id = ?1",
            id,
        )?;
        let message = c.text.is_none().then(|| c.native.clone());
        let cause = StaleCause::Revision {
            author: c.author,
            unit: self.stream_unit_key(c.unit)?,
            at: c.at,
            words: c.text,
        };
        Ok((cause, message, Some(c.native)))
    }

    fn tombstone_cause(&self, observed: i64) -> Result<(StaleCause, NativeId)> {
        let c = self.changed(
            "SELECT o.author, o.unit, t.at, t.deletion_text, o.native_id
             FROM tombstone t JOIN observed o ON o.id = t.observed WHERE t.observed = ?1",
            observed,
        )?;
        let cause = StaleCause::Tombstone {
            author: c.author,
            unit: self.stream_unit_key(c.unit)?,
            at: c.at,
            shown: c.text.unwrap_or_else(|| MESSAGE_DELETED.to_owned()),
        };
        Ok((cause, c.native))
    }

    fn changed(&self, sql: &str, id: i64) -> Result<Changed> {
        Ok(self.conn().query_row(sql, [id], |r| {
            Ok(Changed {
                author: r.get::<_, S<PersonId>>(0)?.0,
                unit: r.get(1)?,
                at: r.get::<_, T>(2)?.0,
                text: r.get(3)?,
                native: r.get::<_, S<NativeId>>(4)?.0,
            })
        })?)
    }

    /// A stream unit's key, `<stream>~<n>`; none for a thread's unit, which a
    /// refusal does not name.
    fn stream_unit_key(&self, unit: Option<i64>) -> Result<Option<UnitKey>> {
        let Some(unit) = unit else {
            return Ok(None);
        };
        let rec = self.unit_known(UnitId(u(unit)))?;
        let conv = self.conversation_known(rec.conversation)?;
        Ok(match conv.venue {
            ConversationVenue::Stream(s) => Some(UnitKey::new(s, rec.ordinal)),
            _ => None,
        })
    }
}

fn accepted_cause(op: OperationRecord) -> StaleCause {
    if op.state == akoe_model::OperationState::Accepted {
        let words = op.payload.map(|p| match p {
            Payload::Reply { text } => text,
            Payload::Send(s) => s.body,
        });
        StaleCause::Accepted {
            operation: op.number,
            words,
        }
    } else {
        StaleCause::FoundSent {
            operation: op.number,
        }
    }
}
