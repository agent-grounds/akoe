//! The normalized records the cutter reads: a stream message's facts, the unit
//! it joined, a unit of the stream, and the owner's reactions (§AR-testing.2,
//! §AR-store.2.1).
//!
//! A [`Message`] carries what decides membership and closes and nothing else:
//! its time, whether one of the owner's identities wrote it, whether it
//! addresses the owner natively, and its native task. It carries no words, so
//! a message that merely contains the owner's name addresses nothing
//! (§FS-names.1.6). [`Owner`] derives those facts from the native ids an
//! adapter reports, against the owner's identities on every account
//! (§FS-names.4.2), once, when the message is first recorded.

use akoe_model::message::{ObservedMessage, Reaction, TaskState};
use akoe_model::{AttentionMode, NativeId, PersonId, ScopeName, Seal, Timestamp, UnitKind};
use akoe_model::{UnitKey, UnitOrdinal};

/// One message of a stream, as the cutter reads it (§AR-testing.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Its native id.
    pub id: NativeId,
    /// When it was sent, at the network's full precision.
    pub at: Timestamp,
    /// Whether one of the owner's identities wrote it (§FS-names.4.2).
    pub mine: bool,
    /// Whether it addresses one of the owner's identities natively: a
    /// mention, or a native reply to or quote of one of the owner's messages
    /// (§FS-names.1.6, §FS-names.3.2).
    pub addresses_owner: bool,
    /// Its native task's state, where the network has tasks.
    pub task: Option<TaskState>,
    /// When the task took that state, where known; a resolution after the
    /// quiet's end is when the close rule first holds (§FS-names.1.5).
    pub task_since: Option<Timestamp>,
    /// A Slack or Discord channel message the reader marked as a native
    /// thread's root or broadcast reply, which belongs to its thread alone
    /// (§FS-names.1.5).
    pub in_thread: bool,
}

/// A message the stream recorded, and the unit it joined, if any: written
/// once and never revised or cleared (§AR-store.2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    /// The message.
    pub message: Message,
    /// The unit that holds it; `None` for a message no unit holds, such as
    /// room traffic an exchange leaves out (§FS-names.1.6).
    pub unit: Option<UnitOrdinal>,
}

/// One issued unit of a stream: an episode or an exchange (§AR-store.2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// Its ordinal, from 1, never reused (§FS-names.1.5).
    pub ordinal: UnitOrdinal,
    /// [`UnitKind::Episode`] or [`UnitKind::Exchange`]; a native thread is
    /// never cut, so never a unit of a stream.
    pub kind: UnitKind,
    /// When it opened: its opening message's time, where its span starts
    /// (§FS-names.1.6).
    pub opened_at: Timestamp,
    /// The attention mode its room was read in when it opened; `None` for a
    /// direct conversation (§AR-store.2.1).
    pub mode: Option<AttentionMode>,
    /// The scope it was reported under, for a split account.
    pub scope: Option<ScopeName>,
    /// When it sealed and why; a sealed unit takes no new member.
    pub seal: Option<Seal>,
}

impl Unit {
    /// Its reported key, `<stream id>~<n>` (§FS-names.1.5).
    pub fn key(&self, stream: &akoe_model::StreamId) -> UnitKey {
        UnitKey::new(stream.clone(), self.ordinal)
    }

    /// Whether it is still open.
    pub fn is_open(&self) -> bool {
        self.seal.is_none()
    }
}

/// A reaction of one of the owner's identities that stands on a message: the
/// owner's last word when it is on a unit's last member (§FS-names.1.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerReaction {
    /// The message it is on.
    pub on: NativeId,
    /// The emoji, which tells two reactions on one message apart.
    pub emoji: String,
    /// When it was added.
    pub at: Timestamp,
}

/// The owner's identities across every account (§FS-names.4.2), as native
/// ids, each alias of a person included (§AR-store.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Owner(Vec<PersonId>);

impl Owner {
    /// The owner known by `ids`.
    pub fn new(ids: Vec<PersonId>) -> Self {
        Self(ids)
    }

    /// The identities.
    pub fn ids(&self) -> &[PersonId] {
        &self.0
    }

    /// Whether `id` is one of the owner's identities.
    pub fn is(&self, id: &PersonId) -> bool {
        self.0.contains(id)
    }

    /// The cutter's facts of a message first observed: read from its author
    /// and native addressing, never from its words (§FS-names.1.6).
    pub fn message(&self, m: &ObservedMessage) -> Message {
        Message {
            id: m.native_id.clone(),
            at: m.sent_at,
            mine: self.is(&m.author),
            addresses_owner: m.addressing.addresses(&self.0),
            task: m.task,
            task_since: None,
            in_thread: m.thread_mark.is_some(),
        }
    }

    /// The reaction, if one of the owner's identities made it (§FS-names.4.2).
    pub fn reaction(&self, r: &Reaction) -> Option<OwnerReaction> {
        self.is(&r.author).then(|| OwnerReaction {
            on: r.on.clone(),
            emoji: r.emoji.clone(),
            at: r.at,
        })
    }
}
