//! The send socket's answers (§AR-rpc.2, §AR-forge.3, §FS-interfaces.4.1).
//!
//! `accepted` and `unknown` are answers; `rejected` is the error `rejected`,
//! and every refusal an error, so nothing here can be mistaken for a send that
//! was not made. `send` answers its conversation whatever the outcome, so its
//! `rejected` is an answer too (§FS-interfaces.4.1).

use serde::{Deserialize, Serialize};

use akoe_model::{CallerKey, ConversationId, OperationNumber, Outcome, Timestamp};

use crate::exit;

/// `reply` (§AR-forge.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyAnswer {
    /// `accepted` or `unknown`.
    pub outcome: Outcome,
    /// The operation; `null` under a restore's hold.
    pub operation: Option<OperationNumber>,
    /// For `unknown`, the note without the account (§FS-interfaces.3.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `send` (§FS-interfaces.4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendAnswer {
    /// The operation; `null` under a restore's hold.
    pub operation: Option<OperationNumber>,
    /// The caller key.
    pub key: CallerKey,
    /// `accepted`, `rejected` or `unknown`.
    pub outcome: Outcome,
    /// When the network accepted it.
    pub accepted_at: Option<Timestamp>,
    /// Whether this request made the attempt, rather than finding it made.
    pub attempted_now: bool,
    /// The conversation it went into, whatever the outcome; `null` only for
    /// a new mail held by a restore, which Akoe issued no id for
    /// (§FS-interfaces.4.1, §FS-record.2.3).
    pub conversation: Option<ConversationId>,
    /// For `rejected` the network's reason, for `unknown` the note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl SendAnswer {
    /// `akoe send`'s exit: 0 accepted, 3 rejected, 6 unknown.
    pub fn exit_code(&self) -> u8 {
        match self.outcome {
            Outcome::Accepted => exit::OK,
            Outcome::Rejected => exit::REJECTED,
            Outcome::Unknown => exit::UNKNOWN,
        }
    }
}

impl ReplyAnswer {
    /// `akoe-forge reply`'s status word: `accepted` or `unknown`.
    pub fn status(&self) -> &'static str {
        match self.outcome {
            Outcome::Accepted => "accepted",
            Outcome::Rejected => "refused",
            Outcome::Unknown => "unknown",
        }
    }
}
