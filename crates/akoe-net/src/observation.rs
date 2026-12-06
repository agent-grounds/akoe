//! What a reader's completed read found, applied by the actor in one
//! transaction (§AR-networks.2, §AR-overview.4.1).
//!
//! An observation carries the facts a keeper's events carry: the messages with
//! their addressing, each message's reactions as the read found them, edits
//! and deletions, and each conversation's venue and link where the network
//! issues one. The mail reader also reports each message's `To` and `Cc`, and
//! `Bcc` for a message in Sent. It reports only the members the read found on
//! the server (§AR-networks.4).

use akoe_model::diagnosis::CannotVouch;
use akoe_model::message::{ObservedMessage, Reaction, Revision, Tombstone};
use akoe_model::{NativeId, Room, StreamId, Timestamp};

/// A completed read of one scope (§FS-record.1.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// When the read completed: Akoe vouches for quiet up to here
    /// (§FS-names.1.5).
    pub completed_at: Timestamp,
    /// The conversations it found.
    pub conversations: Vec<ObservedConversation>,
    /// The reader's cursor or sync token, committed with what it covers
    /// (§AR-networks.5); none for mail, which lists from the start date.
    pub cursor: Option<String>,
}

/// One conversation a read found (§AR-networks.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedConversation {
    /// Where it is.
    pub venue: VenueFact,
    /// Whether the read selected it: for mail, the thread passed the scope's
    /// selection, or the record already marks it selected (§AR-networks.4).
    pub selected: bool,
    /// Its messages found on the network, in the network's order.
    pub messages: Vec<ObservedMessage>,
    /// Each message's reactions as the read found them.
    pub reactions: Vec<Reaction>,
    /// Edits found.
    pub revisions: Vec<Revision>,
    /// Deletions found.
    pub tombstones: Vec<Tombstone>,
}

/// What a venue is and where it sits (§FS-names.1.1, §FS-names.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VenueFact {
    /// Thread or stream.
    pub venue: Venue,
    /// Its room, or why it has none.
    pub room: RoomFact,
    /// Every native form that names it: `Message-ID`s and the ids
    /// `References` and `In-Reply-To` name, a JID's LID and phone forms
    /// (§FS-names.1.3).
    pub aliases: Vec<NativeId>,
    /// The network's name for a native thread, or the counterpart's or room's
    /// name an episode's title starts with (§FS-interfaces.3.4).
    pub name: Option<String>,
    /// The link the network issues, where it issues one.
    pub link: Option<String>,
}

/// A venue's shape (§FS-names.1.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Venue {
    /// A generic mail thread, threaded by its headers; Akoe issues its id
    /// (§FS-names.1.2, §FS-names.2).
    MailThread,
    /// A native thread, by the network's id.
    Thread {
        /// The thread's id, such as `!room:server/<root event id>`.
        id: NativeId,
    },
    /// A stream, by the network's id, reported as units.
    Stream {
        /// The stream's id.
        id: StreamId,
    },
}

/// A venue's room (§FS-names.3.1, §FS-names.3.2, §AR-networks.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomFact {
    /// A direct conversation, or a thread in one: no room.
    Direct,
    /// In this room.
    In(Room),
    /// A native thread whose parent the adapter could not establish: reported
    /// with no room, and listed as an unsupported mapping.
    ParentUnknown,
}

/// A read that did not finish: the source fails, naming what (§FS-record.1.2).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{diagnosis}")]
pub struct ReadFailure {
    /// The diagnosis the caller is shown.
    pub diagnosis: CannotVouch,
}

impl ReadFailure {
    /// A read of which `what`, such as `read of Sent`, did not finish.
    pub fn incomplete(what: impl Into<String>) -> Self {
        Self {
            diagnosis: CannotVouch::ReadIncomplete(what.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_read_names_what_did_not_finish() {
        // §FS-record.1.2's example.
        assert_eq!(
            ReadFailure::incomplete("read of Sent").to_string(),
            "read of Sent did not finish"
        );
    }
}
