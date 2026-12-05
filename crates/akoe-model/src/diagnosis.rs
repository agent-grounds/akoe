//! The diagnoses a caller is shown, rendered the same by every client
//! (§AR-rpc.3, §FS-interfaces.3.2).
//!
//! A diagnosis renders without the account; the clients put `<account>: ` in
//! front, and `akoe-forge reply` adds `; nothing sent` (§AR-forge.3). A
//! diagnosis may quote what the caller could read anyway, such as the words of
//! the message a stale refusal names, so it is printed to the caller and never
//! logged: a log line takes only [`Refusal::word`] (§FS-privacy.2.3).

use std::fmt;

use crate::conversation::{ConversationId, UnitKey};
use crate::generation::Generation;
use crate::ids::{CallerKey, OperationNumber, PersonId};
use crate::name::ProjectName;
use crate::payload::PayloadPart;
use crate::time::Timestamp;

#[path = "diagnosis_lines.rs"]
mod lines;

pub use lines::{
    CannotVouch, SettleRefusal, UnknownNote, line, refused_line, refused_note, settle_failed_line,
    settle_refused_line,
};

/// Why admission refused a request, before anything was sent (§AR-ledger.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The caller key is in the ledger with another payload (§FS-sending.7).
    KeyConflict {
        /// The key.
        key: CallerKey,
        /// The operation that holds it.
        operation: OperationNumber,
        /// The first part that differs.
        differs: PayloadPart,
    },
    /// A keeper without its lease (§FS-sending.5.6); code `cannot-vouch`.
    CannotVouchNewest,
    /// An operation on the conversation is `unknown` with no finding, or still
    /// being attempted (§FS-sending.5.2).
    Blocked {
        /// The blocking operation.
        operation: OperationNumber,
        /// Whether it is still being attempted, rather than `unknown`.
        attempting: bool,
    },
    /// The request's generation is older than the conversation's
    /// (§FS-sending.5.3).
    Stale(StaleCause),
    /// Another payload is admitted at this generation (§FS-sending.5.4).
    UsedGeneration {
        /// The operation that uses it.
        operation: OperationNumber,
        /// The generation.
        generation: Generation,
    },
    /// The account's adapter cannot send (§AR-ledger.2 step 7).
    CannotSend,
    /// The account's `replies` setting is off (§FS-sending.8).
    RepliesOff,
    /// The `--as` project is not among the account's senders (§FS-sending.8).
    SenderNotAllowed(ProjectName),
    /// The record quota is full (§FS-record.4.3).
    QuotaFull {
        /// The quota, in bytes.
        bytes: u64,
    },
    /// The descriptor names another account, or an identity paired since
    /// (§AR-forge.4).
    OtherAccount,
    /// The descriptor's version is one this Akoe does not know (§AR-forge.4).
    UnknownVersion(u64),
    /// A mail reply whose newest message's headers could not be read
    /// (§AR-networks.4); code `cannot-vouch`.
    HeadersUnread,
    /// `--subject` on a chat account (§FS-interfaces.4.1).
    SubjectOnChat,
    /// The adapter cannot render the payload, such as an address that does
    /// not parse (§AR-ledger.2 step 8).
    Unrenderable(String),
}

/// What moved a conversation past a stale request's generation
/// (§AR-ledger.2 step 5, §FS-sending.5.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaleCause {
    /// A message, with the unit it belongs to if any; its words where a read
    /// finished, else its author and time alone (§AR-store.4).
    Message {
        /// Its author.
        author: PersonId,
        /// Its unit, on a stream.
        unit: Option<UnitKey>,
        /// When it was sent.
        at: Timestamp,
        /// Its words, where they could be read.
        words: Option<String>,
    },
    /// An edit, with the unit it is in.
    Revision {
        /// The message's author.
        author: PersonId,
        /// Its unit, on a stream.
        unit: Option<UnitKey>,
        /// When it was edited.
        at: Timestamp,
        /// The new words, where they could be read.
        words: Option<String>,
    },
    /// A deletion, named by author, time and unit, never by the deleted words.
    Tombstone {
        /// The message's author.
        author: PersonId,
        /// Its unit, on a stream.
        unit: Option<UnitKey>,
        /// When it was deleted.
        at: Timestamp,
        /// The deletion text the answer shows (§FS-record.6.2).
        shown: String,
    },
    /// An operation recorded `accepted`.
    Accepted {
        /// The operation.
        operation: OperationNumber,
        /// Its words, where they are still held.
        words: Option<String>,
    },
    /// A person's finding of `sent`.
    FoundSent {
        /// The operation found sent.
        operation: OperationNumber,
    },
    /// A merge, named by the other issued id and when it was found.
    Merge {
        /// The other issued id.
        other: ConversationId,
        /// When the merge was found.
        found_at: Timestamp,
    },
}

fn unit_part(unit: &Option<UnitKey>) -> String {
    unit.as_ref()
        .map_or_else(String::new, |u| format!(" in {}", u.short()))
}

impl fmt::Display for StaleCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StaleCause::Message {
                author,
                unit,
                at,
                words,
            } => {
                write!(f, "newer message from {author}{}", unit_part(unit))?;
                match words {
                    Some(w) => write!(f, ": \"{w}\""),
                    None => write!(f, " at {at}"),
                }
            }
            StaleCause::Revision {
                author,
                unit,
                at,
                words,
            } => {
                write!(f, "{author} edited a message{}", unit_part(unit))?;
                match words {
                    Some(w) => write!(f, ": \"{w}\""),
                    None => write!(f, " at {at}"),
                }
            }
            StaleCause::Tombstone {
                author,
                unit,
                at,
                shown,
            } => {
                write!(
                    f,
                    "{author} deleted a message{} at {at}: \"{shown}\"",
                    unit_part(unit)
                )
            }
            StaleCause::Accepted {
                operation,
                words: Some(w),
            } => {
                write!(f, "operation {operation} was accepted: \"{w}\"")
            }
            StaleCause::Accepted {
                operation,
                words: None,
            } => {
                write!(f, "operation {operation} was accepted")
            }
            StaleCause::FoundSent { operation } => {
                write!(f, "operation {operation} was found sent")
            }
            StaleCause::Merge { other, found_at } => {
                write!(f, "found to be one thread with {other} at {found_at}")
            }
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::KeyConflict {
                key,
                operation,
                differs,
            } => {
                write!(f, "key {key} is operation {operation} with {differs}")
            }
            Refusal::CannotVouchNewest => {
                f.write_str("cannot vouch it has seen the newest messages")
            }
            Refusal::Blocked {
                operation,
                attempting: false,
            } => {
                write!(f, "blocked: operation {operation} may have been accepted")
            }
            Refusal::Blocked {
                operation,
                attempting: true,
            } => {
                write!(f, "blocked: operation {operation} is being attempted")
            }
            Refusal::Stale(cause) => write!(f, "stale: {cause}"),
            Refusal::UsedGeneration {
                operation,
                generation,
            } => write!(
                f,
                "used generation: operation {operation} holds generation {generation} with \
                 other words"
            ),
            Refusal::CannotSend => f.write_str("this account cannot send"),
            Refusal::RepliesOff => f.write_str("replies are off on this account"),
            Refusal::SenderNotAllowed(p) => write!(f, "{p} is not among this account's senders"),
            Refusal::QuotaFull { bytes } => write!(f, "record quota {bytes} bytes reached"),
            Refusal::OtherAccount => f.write_str("the reply target names another account"),
            Refusal::UnknownVersion(v) => {
                write!(
                    f,
                    "the reply target is of akoe version {v}, which this akoe does not know"
                )
            }
            Refusal::HeadersUnread => f.write_str("cannot read the newest message's headers"),
            Refusal::SubjectOnChat => f.write_str("a chat account takes no subject"),
            Refusal::Unrenderable(why) => write!(f, "cannot render the message: {why}"),
        }
    }
}

impl Refusal {
    /// Whether the refusal is answered `cannot-vouch` rather than `refused`
    /// (§AR-rpc.3).
    pub fn is_cannot_vouch(&self) -> bool {
        matches!(self, Refusal::CannotVouchNewest | Refusal::HeadersUnread)
    }

    /// A word for the log, which carries no content (§AR-overview.6).
    pub fn word(&self) -> &'static str {
        match self {
            Refusal::KeyConflict { .. } => "key-conflict",
            Refusal::CannotVouchNewest => "cannot-vouch",
            Refusal::Blocked { .. } => "blocked",
            Refusal::Stale(_) => "stale",
            Refusal::UsedGeneration { .. } => "used-generation",
            Refusal::CannotSend => "cannot-send",
            Refusal::RepliesOff => "replies-off",
            Refusal::SenderNotAllowed(_) => "sender",
            Refusal::QuotaFull { .. } => "quota",
            Refusal::OtherAccount => "other-account",
            Refusal::UnknownVersion(_) => "descriptor-version",
            Refusal::HeadersUnread => "headers-unread",
            Refusal::SubjectOnChat => "subject",
            Refusal::Unrenderable(_) => "unrenderable",
        }
    }

    /// The operation the refusal names, which the error carries
    /// (§AR-rpc.1).
    pub fn operation(&self) -> Option<OperationNumber> {
        match self {
            Refusal::KeyConflict { operation, .. }
            | Refusal::Blocked { operation, .. }
            | Refusal::UsedGeneration { operation, .. }
            | Refusal::Stale(StaleCause::Accepted { operation, .. })
            | Refusal::Stale(StaleCause::FoundSent { operation }) => Some(*operation),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "diagnosis_tests.rs"]
mod tests;
