//! What the ledger hands a sender and what it gets back (§AR-networks.2,
//! §AR-ledger.3).
//!
//! The ledger renders an admitted operation into frozen bytes in the admission
//! transaction, marks it `attempting` and commits, and only then hands the
//! frozen bytes to one `attempt`, whose answer it records in one transaction.

use akoe_model::mail::MailHeaders;
use akoe_model::payload::Payload;
use akoe_model::{NativeId, OperationKind, OperationNumber, Outcome, PersonId, StreamId};

/// An admitted operation, with what rendering it needs (§AR-ledger.2 step 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    /// Its number.
    pub number: OperationNumber,
    /// Reply or send.
    pub kind: OperationKind,
    /// The payload, frozen at admission.
    pub payload: Payload,
    /// The account's own verified identity, which the message is from.
    pub from: PersonId,
    /// Every identity of the owner's, left out of a Reply All
    /// (§FS-sending.11).
    pub owner: Vec<PersonId>,
    /// Where a reply goes, or a chat send's stream; none for a new mail.
    pub context: Option<ReplyContext>,
}

/// What a reply or a chat send is rendered against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyContext {
    /// The newest message's headers, from the mail index or an accepted
    /// operation's frozen bytes (§AR-networks.4, §FS-sending.11).
    Mail(MailHeaders),
    /// The contact's or group's stream (§FS-sending.7).
    Chat {
        /// The stream.
        stream: StreamId,
    },
}

/// The exact bytes the one attempt submits, and the native id assigned before
/// submission where the network lets it (§AR-ledger.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frozen {
    /// The bytes, in the adapter's own encoding: for mail, the RFC 5322
    /// message.
    pub bytes: Vec<u8>,
    /// The assigned native id, such as `<akoe.7.3f9c@example.org>`.
    pub native_id: Option<NativeId>,
}

/// How the one attempt ended (§FS-sending.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    /// The network acknowledged it, with its own id where it returned one.
    Accepted {
        /// The network's id for the message.
        network_id: Option<NativeId>,
    },
    /// Definitively refused, or failed before any byte could reach the network.
    Rejected {
        /// The network's reason, for the caller only.
        why: String,
    },
    /// It may have reached the network, and no acknowledgement came.
    Unknown {
        /// What cut it off, for the caller only.
        why: String,
    },
}

impl Attempt {
    /// The outcome the ledger records.
    pub fn outcome(&self) -> Outcome {
        match self {
            Attempt::Accepted { .. } => Outcome::Accepted,
            Attempt::Rejected { .. } => Outcome::Rejected,
            Attempt::Unknown { .. } => Outcome::Unknown,
        }
    }
}

/// Work an accepted operation owes, repeated until it succeeds and never by
/// sending again (§AR-ledger.3, §FS-sending.11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUp {
    /// The accepted operation.
    pub operation: OperationNumber,
    /// What is owed.
    pub kind: FollowUpKind,
    /// The operation's frozen bytes.
    pub frozen: Frozen,
}

/// The kinds of follow-up (§AR-ledger.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowUpKind {
    /// File the sent copy into this folder; a retry first searches it for the
    /// operation's `Message-ID`.
    SentFiling {
        /// The Sent folder.
        folder: String,
    },
    /// Apply a label, on a server that has labels (Gmail).
    Label {
        /// The label, as `--label` gave it.
        label: String,
    },
}

/// A follow-up that did not finish; the actor tries it again on its next pass.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("follow-up did not finish: {0}")]
pub struct Transient(pub String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attempt_maps_to_its_outcome() {
        // §AR-networks.2's example: 550 at RCPT TO is rejected; a reset after `.` is unknown.
        let rcpt = Attempt::Rejected {
            why: "550 at RCPT TO".into(),
        };
        let reset = Attempt::Unknown {
            why: "reset after the final .".into(),
        };
        assert_eq!(rcpt.outcome(), Outcome::Rejected);
        assert_eq!(reset.outcome(), Outcome::Unknown);
        assert_eq!(
            Attempt::Accepted { network_id: None }.outcome(),
            Outcome::Accepted
        );
    }
}
