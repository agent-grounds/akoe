//! A stream's records as the cutter holds them: its units, its messages in
//! recording order with their memberships, and the owner's standing reactions
//! (§AR-crates.1, §AR-store.2.1).
//!
//! The actor loads them from the store and commits what the cutter returns.
//! To cut, the newest unit and the messages recorded from the open unit's
//! first message on are enough, since only the open unit takes members and an
//! exchange reaches back no further than its opening message (§FS-names.1.6).
//! A closed unit stays reported, and only the newest unit carries the live
//! reply descriptor (§FS-names.1.5).

use akoe_model::message::{Reaction, TaskState};
use akoe_model::{NativeId, Timestamp, UnitKind, UnitOrdinal};

use crate::record::{Message, Owner, OwnerReaction, Recorded, Unit};

/// Records that break the invariants of §AR-store.2.1. Its text names
/// ordinals only, never a network id, so it may reach a log (§FS-privacy.2.3).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StreamError {
    /// Ordinals that do not strictly increase.
    #[error("unit ~{found} follows ~{after}: ordinals strictly increase")]
    OrdinalOrder {
        /// The ordinal before.
        after: UnitOrdinal,
        /// The ordinal found after it.
        found: UnitOrdinal,
    },
    /// An unsealed unit that is not the newest.
    #[error("unit ~{0} is open but not the newest: a stream has one open unit")]
    OpenNotNewest(UnitOrdinal),
    /// A unit of a stream of kind `thread`.
    #[error("unit ~{0} is a thread: a native thread is never a unit of a stream")]
    ThreadUnit(UnitOrdinal),
    /// A membership of a unit past the newest.
    #[error("a message is a member of ~{0}, past the newest unit")]
    UnknownUnit(UnitOrdinal),
    /// The open unit's members were not given.
    #[error("unit ~{0} is open, but none of its members was given")]
    OpenWithoutMembers(UnitOrdinal),
    /// One native id recorded twice.
    #[error("a message is recorded twice")]
    Duplicate,
}

/// A stream's records (§AR-store.2.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stream {
    pub(crate) units: Vec<Unit>,
    pub(crate) messages: Vec<Recorded>,
    pub(crate) reactions: Vec<OwnerReaction>,
}

impl Stream {
    /// A stream with no records yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The records the store holds: units in ordinal order, messages in
    /// recording order, and the owner's reactions that stand.
    pub fn load(
        units: Vec<Unit>,
        messages: Vec<Recorded>,
        reactions: Vec<OwnerReaction>,
    ) -> Result<Self, StreamError> {
        for pair in units.windows(2) {
            if pair[1].ordinal <= pair[0].ordinal {
                return Err(StreamError::OrdinalOrder {
                    after: pair[0].ordinal,
                    found: pair[1].ordinal,
                });
            }
            if pair[0].is_open() {
                return Err(StreamError::OpenNotNewest(pair[0].ordinal));
            }
        }
        if let Some(u) = units.iter().find(|u| u.kind == UnitKind::Thread) {
            return Err(StreamError::ThreadUnit(u.ordinal));
        }
        let newest = units.last().map(|u| u.ordinal);
        for r in &messages {
            if let Some(n) = r.unit
                && newest.is_none_or(|top| n > top)
            {
                return Err(StreamError::UnknownUnit(n));
            }
        }
        let mut ids: Vec<&NativeId> = messages.iter().map(|r| &r.message.id).collect();
        ids.sort();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err(StreamError::Duplicate);
        }
        let stream = Self {
            units,
            messages,
            reactions,
        };
        if let Some(open) = stream.open()
            && stream.members(open.ordinal).next().is_none()
        {
            return Err(StreamError::OpenWithoutMembers(open.ordinal));
        }
        Ok(stream)
    }

    /// Its units, in ordinal order.
    pub fn units(&self) -> &[Unit] {
        &self.units
    }

    /// Its messages, in recording order.
    pub fn messages(&self) -> &[Recorded] {
        &self.messages
    }

    /// The owner's reactions that stand.
    pub fn reactions(&self) -> &[OwnerReaction] {
        &self.reactions
    }

    /// Unit `n`, if the records hold it.
    pub fn unit(&self, n: UnitOrdinal) -> Option<&Unit> {
        self.units.iter().find(|u| u.ordinal == n)
    }

    /// The newest unit: the one that carries the live reply descriptor
    /// (§FS-names.1.5, §FS-interfaces.3.1).
    pub fn newest(&self) -> Option<&Unit> {
        self.units.last()
    }

    /// The open unit, if one is open: at most one is (§AR-store.2.1).
    pub fn open(&self) -> Option<&Unit> {
        self.units.last().filter(|u| u.is_open())
    }

    /// The members of unit `n`, in recording order.
    pub fn members(&self, n: UnitOrdinal) -> impl Iterator<Item = &Message> {
        self.messages
            .iter()
            .filter(move |r| r.unit == Some(n))
            .map(|r| &r.message)
    }

    /// The record of the message `id`, if the stream holds it.
    pub fn get(&self, id: &NativeId) -> Option<&Recorded> {
        self.messages.iter().find(|r| &r.message.id == id)
    }

    /// Whether unit `n` carries the live reply descriptor: only the newest
    /// does, and older units are copy-only (§FS-names.1.5).
    pub fn carries_descriptor(&self, n: UnitOrdinal) -> bool {
        self.newest().is_some_and(|u| u.ordinal == n)
    }

    /// The units a source answers with: every one, sealed or open, while a
    /// scope holds the stream and its room is not read `none`, and none
    /// otherwise. A close never stops reporting a unit; leaving out a retired
    /// one is the store's (§FS-record.4.1, §FS-names.6).
    pub fn reported(&self, reading: &crate::Reading) -> Vec<UnitOrdinal> {
        if !reading.answers() {
            return Vec::new();
        }
        self.units.iter().map(|u| u.ordinal).collect()
    }

    /// Records a reaction the network reported: one of the owner's that was
    /// added stands, and a removed one no longer does (§FS-names.1.5).
    pub fn react(&mut self, r: &Reaction, owner: &Owner) {
        let Some(mine) = owner.reaction(r) else {
            return;
        };
        self.reactions
            .retain(|x| !(x.on == mine.on && x.emoji == mine.emoji));
        if r.added {
            self.reactions.push(mine);
        }
    }

    /// Records a native task's state, taken at `at` where the network says
    /// when, and unknown otherwise, so a close is never dated when Akoe
    /// noticed it; a state reported again as it stands keeps the time it
    /// took it. False if the stream holds no such message (§FS-names.1.5,
    /// §FS-names.1.5.1).
    pub fn set_task(&mut self, id: &NativeId, state: TaskState, at: Option<Timestamp>) -> bool {
        match self.messages.iter_mut().find(|r| &r.message.id == id) {
            Some(r) => {
                if r.message.task != Some(state) {
                    r.message.task = Some(state);
                    r.message.task_since = at;
                }
                true
            }
            None => false,
        }
    }

    pub(crate) fn next_ordinal(&self) -> UnitOrdinal {
        self.units
            .last()
            .map_or(UnitOrdinal::FIRST, |u| u.ordinal.next())
    }
}
