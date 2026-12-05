//! The pieces several answers share: a unit, a message, a reaction, a gap
//! (§AR-rpc.2.1, §AR-forge.2).
//!
//! A unit is what the read methods answer. Its fields are what `akoe-forge`
//! maps onto ephor's conversation and `akoe thread` prints; `akoed` decides
//! every one of them, and a client renders them without a rule of its own.

use std::fmt;

use serde::{Deserialize, Serialize};

use akoe_model::message::{Attachment, TaskState};
use akoe_model::{
    ConversationId, GapId, Interval, OperationNumber, PersonId, ProjectName, Reason,
    ReplyDescriptor, Room, Seal, Timestamp, UnitKind,
};

/// An answer with nothing to say: done.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {}

/// `wait`'s cursor: opaque to the caller (§AR-rpc.2).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cursor(pub String);

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One unit, as `messages` answers it (§AR-rpc.2.1, §AR-forge.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitView {
    /// Its reported id: a thread's id, or `<stream>~<n>`.
    pub id: ConversationId,
    /// Thread, episode or exchange.
    pub kind: UnitKind,
    /// Its title (§FS-interfaces.3.4).
    pub title: String,
    /// The link the network issues, where it issues one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When it last moved.
    pub updated_at: Timestamp,
    /// Its room; absent for a direct conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Room>,
    /// §FS-names.3.2's reasons.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<Reason>,
    /// Every member, in order.
    pub messages: Vec<MessageView>,
    /// The reply descriptor, only where it is live and may be offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyDescriptor>,
}

/// One message (§AR-forge.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageView {
    /// Its author, in §FS-names.4.4's form.
    pub author: PersonId,
    /// The author's display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    /// Whether one of the owner's identities wrote it (§FS-names.4.2).
    pub mine: bool,
    /// When it was first sent, at the network's full precision.
    pub when: Timestamp,
    /// The newest revision's words, or the deletion text.
    pub text: String,
    /// Its files; absent where files are not observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
    /// Its reactions; absent where the network does not report them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reactions: Option<Vec<ReactionView>>,
    /// Its native task, where the network tracks one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskState>,
    /// Its revision, 1 for the words first seen.
    pub revision: u32,
    /// Whether it was edited: true from revision 2.
    pub edited: bool,
    /// Whether it was deleted.
    pub deleted: bool,
    /// For a message Akoe sent, its operation (`thread` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<OperationNumber>,
    /// For a message Akoe sent, the project it was sent `--as` (`thread` only).
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub as_project: Option<ProjectName>,
}

/// One emoji's reactions on a message (§FS-interfaces.3.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionView {
    /// The emoji.
    pub emoji: String,
    /// Who reacted with it.
    pub users: Vec<PersonId>,
    /// Whether one of the owner's identities did.
    pub mine: bool,
}

/// One unit as `thread` answers it, its seal and retirement included
/// (§FS-interfaces.4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadUnit {
    /// Its reported id.
    pub id: ConversationId,
    /// Thread, episode or exchange.
    pub kind: UnitKind,
    /// Its title.
    pub title: String,
    /// Its room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Room>,
    /// When and why it sealed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<Seal>,
    /// Whether a person retired it.
    pub retired: bool,
    /// Its messages, in order.
    pub messages: Vec<MessageView>,
    /// The descriptor, on a live unit wherever the account can send.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyDescriptor>,
}

/// An issued id found to be the same thread (§FS-names.1.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeView {
    /// The other id.
    pub id: ConversationId,
    /// When the merge was found.
    pub found_at: Timestamp,
}

/// A gap (§FS-record.3.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapView {
    /// Its number, which `akoe ack-gap` takes.
    pub id: GapId,
    /// The interval that cannot be recovered.
    pub interval: Interval,
    /// Whether a person acknowledged it.
    pub acknowledged: bool,
    /// Until when `akoe:attention` lists its receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_until: Option<Timestamp>,
}
