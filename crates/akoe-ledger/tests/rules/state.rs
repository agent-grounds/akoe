//! The in-memory store's rows, and the reads that span them: a merge set and
//! a descriptor's counter, which another conversation of the set joins at the
//! merge's generation (§AR-store.2, §AR-ledger.2).

use std::collections::{BTreeMap, BTreeSet};

use akoe_ledger::{FollowUpRow, GenerationFact, ObservedRow, OperationRecord, OwnMessage};
use akoe_model::mail::MailHeaders;
use akoe_model::{
    CalendarDate, ConversationId, ConversationKey, Generation, IdentityEpoch, IssuedId, NativeId,
    OperationNumber, OperationState, StreamId, UnitKey,
};

/// One conversation row.
#[derive(Debug, Clone)]
pub struct Conv {
    pub generation: Generation,
    pub reported: ConversationId,
    pub stream: Option<StreamId>,
    pub newest_unit: Option<UnitKey>,
    pub headers: Option<MailHeaders>,
    pub aliases: Vec<NativeId>,
    pub labels: Vec<String>,
}

/// Everything the store holds.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub conversations: BTreeMap<ConversationKey, Conv>,
    /// Each merge in order, with the generation it advanced the set to.
    pub merges: Vec<(ConversationKey, ConversationKey, Generation)>,
    pub facts: Vec<(ConversationKey, Generation, GenerationFact)>,
    pub observed: BTreeMap<NativeId, ObservedRow>,
    pub own: Vec<OwnMessage>,
    pub operations: BTreeMap<OperationNumber, OperationRecord>,
    pub follow_ups: Vec<(FollowUpRow, bool)>,
    pub restored: Option<CalendarDate>,
    pub record_bytes: u64,
    /// What an inserted operation adds to `record_bytes`, as its payload,
    /// identity and frozen bytes add pages on disk; nothing unless a test
    /// sets it (§AR-store.5.1).
    pub row_bytes: u64,
    /// The least number the next operation takes, so examples keep theirs.
    pub first_number: u64,
    /// The unit the fake cutter gives Akoe's own chat message.
    pub own_unit: Option<UnitKey>,
}

impl State {
    /// The merge set of `key`, the canonical (lowest) key first.
    pub fn set_of(&self, key: ConversationKey) -> Vec<ConversationKey> {
        let mut set = vec![key];
        loop {
            let before = set.len();
            for (a, b, _) in &self.merges {
                for (x, y) in [(a, b), (b, a)] {
                    if set.contains(x) && !set.contains(y) {
                        set.push(*y);
                    }
                }
            }
            if set.len() == before {
                break;
            }
        }
        set.sort();
        set
    }

    pub fn canonical(&self, key: ConversationKey) -> ConversationKey {
        self.set_of(key)[0]
    }

    pub fn next_key(&self) -> ConversationKey {
        ConversationKey(self.conversations.keys().last().map_or(1, |k| k.get() + 1))
    }

    pub fn insert(&mut self, conv: Conv) -> ConversationKey {
        let key = self.next_key();
        self.conversations.insert(key, conv);
        key
    }

    /// The generation at which each other conversation of `key`'s set joined
    /// `key`'s counter: that of the merge that put it in `key`'s set, the
    /// merges replayed in order.
    pub fn joined(&self, key: ConversationKey) -> BTreeMap<ConversationKey, Generation> {
        let mut sets: BTreeMap<ConversationKey, BTreeSet<ConversationKey>> = BTreeMap::new();
        let mut joined = BTreeMap::new();
        for &(a, b, g) in &self.merges {
            let of = |k| sets.get(&k).cloned().unwrap_or_else(|| BTreeSet::from([k]));
            let (sa, sb) = (of(a), of(b));
            if sa.contains(&b) {
                continue;
            }
            let theirs = [(&sa, &sb), (&sb, &sa)]
                .into_iter()
                .find_map(|(ours, theirs)| ours.contains(&key).then_some(theirs));
            for k in theirs.into_iter().flatten() {
                joined.insert(*k, g);
            }
            let union: BTreeSet<_> = sa.union(&sb).copied().collect();
            for k in &union {
                sets.insert(*k, union.clone());
            }
        }
        joined
    }

    /// Whether a generation `g` of conversation `c` is on `key`'s counter:
    /// all of `key`'s own, and another's from the merge that joined it on.
    pub fn on_counter(&self, key: ConversationKey, c: ConversationKey, g: Generation) -> bool {
        c == key || self.joined(key).get(&c).is_some_and(|at| g >= *at)
    }

    /// The first fact above `after` on `key`'s counter: its own facts, and
    /// the rest of its merge set's from the merge's generation on.
    pub fn first_fact_after(
        &self,
        key: ConversationKey,
        after: Generation,
    ) -> Option<GenerationFact> {
        let set = self.set_of(key);
        let counts = |c: ConversationKey, g: Generation| g > after && self.on_counter(key, c, g);
        let facts = self
            .facts
            .iter()
            .filter(|(c, g, _)| set.contains(c) && counts(*c, *g))
            .map(|(_, g, f)| (*g, f.clone()));
        let ops = self.operations.values().filter_map(|op| {
            let g = op
                .advanced_to
                .filter(|g| set.contains(&op.conversation) && counts(op.conversation, *g))?;
            Some(match op.state {
                OperationState::Accepted => (g, GenerationFact::Accepted(op.number)),
                _ => (g, GenerationFact::FoundSent(op.number)),
            })
        });
        facts.chain(ops).min_by_key(|(g, _)| *g).map(|(_, f)| f)
    }
}

fn issued(key: ConversationKey) -> ConversationId {
    ConversationId::from(IssuedId::new(key, IdentityEpoch::FIRST))
}

/// A new mail thread's row.
pub fn mail_thread(key: ConversationKey, alias: Option<NativeId>) -> Conv {
    Conv {
        generation: Generation::ZERO,
        reported: issued(key),
        stream: None,
        newest_unit: None,
        headers: None,
        aliases: alias.into_iter().collect(),
        labels: vec![],
    }
}

/// A stream's row, with no unit open yet.
pub fn stream_row(stream: &StreamId) -> Conv {
    Conv {
        generation: Generation::ZERO,
        reported: ConversationId::from(stream.clone()),
        stream: Some(stream.clone()),
        newest_unit: None,
        headers: None,
        aliases: vec![],
        labels: vec![],
    }
}
