//! The `merge` table: two conversations late evidence shows to be one thread
//! (§AR-store.2, §FS-names.1.4).
//!
//! A merge makes its conversations one set whose canonical conversation is
//! the one with the lowest key. In the merge's transaction the set's
//! generation becomes one past the greater of the two, recorded on the row;
//! from then on every fact on either advances the canonical's. A
//! conversation's lineage is what counts for a draft made on it: its own
//! facts, the facts of conversations merged into its set from the merge on,
//! and those merges (§AR-ledger.2 step 5).

use std::collections::{BTreeMap, BTreeSet};

use akoe_model::{ConversationId, ConversationKey, Generation, Timestamp};
use rusqlite::params;

use crate::codec::{T, i, u};
use crate::error::Result;
use crate::store::Tx;

/// What a merge did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Merged {
    /// The set's canonical conversation.
    pub canonical: ConversationKey,
    /// The set's generation after the merge.
    pub generation: Generation,
    /// False when the two were one set already, which records nothing.
    pub new: bool,
}

/// Another conversation of a set, as `thread` names it (§FS-interfaces.4.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRecord {
    /// Its key.
    pub other: ConversationKey,
    /// Its reported id.
    pub other_id: ConversationId,
    /// When the merge that joined it was found.
    pub found_at: Timestamp,
    /// The generation that merge advanced the set to.
    pub generation: Generation,
}

/// A merge that joined other conversations into a lineage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Join {
    /// The merge's observation sequence.
    pub seq: i64,
    /// When it was found.
    pub found_at: Timestamp,
    /// The generation it recorded.
    pub generation: Generation,
    /// The conversation the merge row names on the joining side.
    pub named: ConversationKey,
    /// The conversations it joined to the lineage.
    pub joined: Vec<ConversationKey>,
}

/// The facts that count for a draft on one conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Lineage {
    /// Each conversation whose facts count, with the sequence after which
    /// they count.
    pub since: BTreeMap<ConversationKey, i64>,
    /// The merges that joined conversations to it.
    pub joins: Vec<Join>,
}

impl Tx<'_> {
    /// Records that `a` and `b` are one thread, found at `found_at`
    /// (§AR-store.2).
    pub fn merge(
        &self,
        a: ConversationKey,
        b: ConversationKey,
        found_at: Timestamp,
    ) -> Result<Merged> {
        let (ca, cb) = (self.canonical(a)?, self.canonical(b)?);
        if ca == cb {
            return Ok(Merged {
                canonical: ca,
                generation: self.generation(ca)?,
                new: false,
            });
        }
        let generation = Generation::merged(self.generation(ca)?, self.generation(cb)?);
        let (canonical, joining) = (ca.min(cb), ca.max(cb));
        // A mail thread's room lives on its set's canonical row: the set keeps
        // the canonical's, or takes the joining set's (§AR-store.2.2).
        self.conn().execute(
            "UPDATE conversation
             SET room = (SELECT room FROM conversation WHERE key = ?2 AND native IS NULL)
             WHERE key = ?1 AND room IS NULL AND native IS NULL",
            params![i(canonical.0), i(joining.0)],
        )?;
        self.conn().execute(
            "UPDATE conversation SET canonical = ?1 WHERE canonical IN (?2, ?3)",
            params![i(canonical.0), i(ca.0), i(cb.0)],
        )?;
        self.conn().execute(
            "UPDATE conversation SET generation = ?1 WHERE key = ?2",
            params![i(generation.0), i(canonical.0)],
        )?;
        let seq = self.next_seq()?;
        self.conn().execute(
            "INSERT INTO merge (a, b, found_at, generation, seq) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                i(a.min(b).0),
                i(a.max(b).0),
                T(found_at),
                i(generation.0),
                seq
            ],
        )?;
        tracing::info!(
            a = a.0,
            b = b.0,
            canonical = canonical.0,
            "conversations merged"
        );
        Ok(Merged {
            canonical,
            generation,
            new: true,
        })
    }

    /// The other conversations of `key`'s set, each with the merge that
    /// joined it, as `thread` and the diagnostics name them (§FS-names.1.4).
    pub fn merges_of(&self, key: ConversationKey) -> Result<Vec<MergeRecord>> {
        let lineage = self.lineage(key)?;
        let mut out = Vec::new();
        for join in &lineage.joins {
            for other in &join.joined {
                let rec = self.conversation_known(*other)?;
                out.push(MergeRecord {
                    other: *other,
                    other_id: rec.reported,
                    found_at: join.found_at,
                    generation: join.generation,
                });
            }
        }
        out.sort_by_key(|m| m.other);
        Ok(out)
    }

    /// The lineage of `key`: which facts count for a draft made on it.
    pub(crate) fn lineage(&self, key: ConversationKey) -> Result<Lineage> {
        let merges: Vec<(i64, i64, T, i64, i64)> = {
            let mut st = self
                .conn()
                .prepare_cached("SELECT a, b, found_at, generation, seq FROM merge ORDER BY seq")?;
            st.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        let mut lineage = Lineage::default();
        lineage.since.insert(key, 0);
        // Each conversation's component as the merges are replayed in order.
        let mut comp: BTreeMap<ConversationKey, BTreeSet<ConversationKey>> = BTreeMap::new();
        let component = |comp: &BTreeMap<_, BTreeSet<_>>, k: ConversationKey| {
            comp.get(&k).cloned().unwrap_or_else(|| BTreeSet::from([k]))
        };
        for (a, b, found_at, generation, seq) in merges {
            let (a, b) = (ConversationKey(u(a)), ConversationKey(u(b)));
            let (sa, sb) = (component(&comp, a), component(&comp, b));
            let ours = if sa.contains(&key) {
                Some((sb.clone(), b))
            } else if sb.contains(&key) {
                Some((sa.clone(), a))
            } else {
                None
            };
            if let Some((theirs, named)) = ours {
                for k in &theirs {
                    lineage.since.insert(*k, seq);
                }
                lineage.joins.push(Join {
                    seq,
                    found_at: found_at.0,
                    generation: Generation(u(generation)),
                    named,
                    joined: theirs.into_iter().collect(),
                });
            }
            let union: BTreeSet<_> = sa.union(&sb).copied().collect();
            for k in &union {
                comp.insert(*k, union.clone());
            }
        }
        Ok(lineage)
    }
}
