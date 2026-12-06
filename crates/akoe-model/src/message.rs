//! The network-agnostic facts of a message, as an adapter reports them and the
//! cutter and the store read them (§AR-networks.2, §AR-crates.1).
//!
//! An adapter reports native ids only: who wrote a message, whom its native
//! mentions target, and which message a native reply or quote refers to, with
//! that message's author. The actor decides which ids are the owner's, from
//! the identities of §FS-names.4.2, so a mention, quote or reaction is the
//! owner's from whichever account it came. Times keep the network's full
//! precision; attachment metadata that could not be read is unknown, never
//! "no attachments" (§FS-interfaces.3.4); a tombstone never carries the
//! deleted words (§FS-record.6.2).

use serde::{Deserialize, Serialize};

use crate::ids::{NativeId, PersonId};
use crate::time::Timestamp;

/// One message, as first observed (§AR-networks.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedMessage {
    /// Its native id: a `Message-ID`, a JID message id, a Slack `ts`.
    pub native_id: NativeId,
    /// Its author, in the network's author form (§FS-names.4.4).
    pub author: PersonId,
    /// The author's display name, reported as `author_name`.
    pub author_name: Option<String>,
    /// When it was first sent, at the network's full precision; for mail, its
    /// `Date` in UTC, or its `INTERNALDATE` where `Date` is missing
    /// (§AR-networks.4).
    pub sent_at: Timestamp,
    /// When its server received it, for mail: its `INTERNALDATE`, which orders
    /// a thread and dates it for the start date (§FS-interfaces.3.4).
    pub received_at: Option<Timestamp>,
    /// Its words: kept where the store keeps them, and for mail held for this
    /// answer only (§AR-store.4).
    pub words: Option<String>,
    /// Its files, as metadata.
    pub attachments: Attachments,
    /// How it addresses people natively.
    pub addressing: Addressing,
    /// Its native task and state, from an adapter whose `has_tasks` is true.
    pub task: Option<TaskState>,
    /// On Slack and Discord, a channel message that belongs to a native thread
    /// alone, which the cutter gives no unit of the channel's stream
    /// (§AR-networks.5).
    pub thread_mark: Option<ThreadMark>,
    /// A mail's recipients, which a label room's `mentioned` and the mail
    /// scope read (§AR-networks.2).
    pub recipients: Option<Recipients>,
}

/// How a message addresses people natively (§FS-names.1.6, §AR-networks.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Addressing {
    /// The ids each native mention targets.
    pub mentions: Vec<PersonId>,
    /// For a native reply or quote, the message it refers to and its author.
    pub refers_to: Option<Quoted>,
}

/// The message a native reply or quote refers to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quoted {
    /// The message's native id.
    pub message: NativeId,
    /// That message's author, as a native id.
    pub author: PersonId,
}

/// A message's files: unknown where the adapter could not read them, which is
/// never reported as known-empty (§FS-interfaces.3.4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "files", rename_all = "lowercase")]
pub enum Attachments {
    /// The adapter does not observe files, or could not read them.
    #[default]
    Unknown,
    /// The files known to be on it; empty when it is known to carry none.
    Known(Vec<Attachment>),
}

/// One file, by name, never its contents (§FS-interfaces.3.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// Its name, or where the network gives none a fixed name for its kind.
    pub name: String,
    /// Its media type, where the network states it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Its size in bytes, where the network states it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// The fixed names of files a network gives no name (§FS-interfaces.3.4).
pub mod file_kind {
    /// A photo.
    pub const PHOTO: &str = "photo";
    /// A video.
    pub const VIDEO: &str = "video";
    /// A voice note.
    pub const VOICE: &str = "voice message";
    /// A sticker.
    pub const STICKER: &str = "sticker";
    /// Any other file.
    pub const FILE: &str = "file";
}

/// A native task's state (§AR-networks.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskState {
    /// Open: an episode with an open task does not close (§FS-names.1.5).
    Open,
    /// Resolved.
    Resolved,
}

/// A channel message that belongs to a native thread alone (§AR-networks.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "thread", rename_all = "lowercase")]
pub enum ThreadMark {
    /// The root of the native thread named.
    Root(NativeId),
    /// A reply of the native thread named, also shown in the channel.
    Broadcast(NativeId),
}

/// A mail's recipients, lower case; `bcc` only for a message in Sent
/// (§AR-networks.4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipients {
    /// `To`.
    pub to: Vec<String>,
    /// `Cc`.
    pub cc: Vec<String>,
    /// `Bcc`, for a message in Sent.
    pub bcc: Vec<String>,
}

/// A reaction as the network reports it (§AR-networks.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    /// Who reacted, as a native id.
    pub author: PersonId,
    /// The message it is on.
    pub on: NativeId,
    /// The emoji.
    pub emoji: String,
    /// Added, or removed.
    pub added: bool,
    /// When: the network's time, or where it gives none, the read that first
    /// saw it (§AR-networks.2).
    pub at: Timestamp,
}

/// New words for a known message, which keeps its first time
/// (§FS-record.6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    /// The message edited.
    pub message: NativeId,
    /// Its new words, unmarked.
    pub words: Option<String>,
    /// When the edit was made.
    pub at: Timestamp,
}

/// A deletion of a known message; never the deleted words or files
/// (§FS-record.6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tombstone {
    /// The message deleted.
    pub message: NativeId,
    /// When it was deleted, or found missing.
    pub at: Timestamp,
    /// The network's own deletion text, where it gives one.
    pub deletion_text: Option<String>,
}

/// The neutral text of a deleted message where the network gives none
/// (§FS-record.6.2).
pub const MESSAGE_DELETED: &str = "(message deleted)";

impl Tombstone {
    /// The text the answer shows in place of the deleted words.
    pub fn shown_text(&self) -> &str {
        self.deletion_text.as_deref().unwrap_or(MESSAGE_DELETED)
    }
}

impl Addressing {
    /// Whether it addresses any of `owner` natively: a mention of one of them,
    /// or a reply to or quote of one of their messages (§FS-names.1.6). Words
    /// that merely contain a name address nothing.
    pub fn addresses(&self, owner: &[PersonId]) -> bool {
        self.mentions.iter().any(|m| owner.contains(m))
            || self
                .refers_to
                .as_ref()
                .is_some_and(|q| owner.contains(&q.author))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PersonId {
        s.parse().unwrap()
    }

    #[test]
    fn a_mention_of_another_member_addresses_nothing() {
        // §AR-networks.2's example: Bo's "@Cy" targets Cy; his quote of the owner opens.
        let owner = [p("+15550100"), p("+15550101")];
        let to_cy = Addressing {
            mentions: vec![p("+15550152")],
            refers_to: None,
        };
        assert!(!to_cy.addresses(&owner));
        let quote = Addressing {
            mentions: vec![],
            refers_to: Some(Quoted {
                message: "m1".parse().unwrap(),
                author: p("+15550101"),
            }),
        };
        assert!(quote.addresses(&owner));
        let self_quote = Addressing {
            mentions: vec![],
            refers_to: Some(Quoted {
                message: "m2".parse().unwrap(),
                author: p("+15550151"),
            }),
        };
        assert!(!self_quote.addresses(&owner));
        assert!(!Addressing::default().addresses(&owner));
    }

    #[test]
    fn unknown_files_are_not_no_files() {
        assert_ne!(Attachments::Unknown, Attachments::Known(vec![]));
        assert_eq!(Attachments::default(), Attachments::Unknown);
        let photo = Attachments::Known(vec![Attachment {
            name: file_kind::PHOTO.into(),
            media_type: Some("image/jpeg".into()),
            size: Some(48_213),
        }]);
        let json = serde_json::to_string(&photo).unwrap();
        assert_eq!(serde_json::from_str::<Attachments>(&json).unwrap(), photo);
    }

    #[test]
    fn a_tombstone_shows_the_networks_text_or_the_neutral_one() {
        let at = "2026-12-05T09:30:00Z".parse().unwrap();
        let mut t = Tombstone {
            message: "m1".parse().unwrap(),
            at,
            deletion_text: None,
        };
        assert_eq!(t.shown_text(), "(message deleted)");
        t.deletion_text = Some("This message was deleted".into());
        assert_eq!(t.shown_text(), "This message was deleted");
    }
}
