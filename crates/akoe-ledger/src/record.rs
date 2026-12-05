//! An operation as the ledger records it (§AR-ledger.1, §AR-store.3).
//!
//! It holds its number, kind and state with a timestamp for every state, its
//! destination, the request's identity and its hash, the frozen bytes and the
//! native id assigned before submission, the caller's uid and `--as` project,
//! the diagnosis, a person's resolution, and the generation its acceptance or
//! a finding of `sent` advanced the conversation to.

use akoe_model::payload::{IdentityHash, Payload};
use akoe_model::{
    CallerKey, ConversationKey, Finding, Generation, NativeId, OperationKind, OperationNumber,
    OperationState, ProjectName, Timestamp, UnitKey,
};
use akoe_net::send::Frozen;

/// Who asked: the caller's uid and, for `akoe send`, its `--as` project,
/// which is provenance and never identity (§AR-ledger.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// The caller's uid, from the socket's peer credentials.
    pub uid: u32,
    /// `--as`, for a send.
    pub as_project: Option<ProjectName>,
}

/// A person's finding on an `unknown` operation, recorded beside its outcome
/// (§AR-ledger.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// `sent` or `not-sent`.
    pub finding: Finding,
    /// When it was recorded.
    pub at: Timestamp,
    /// The uid of the person who ran `akoe resolve`.
    pub by_uid: u32,
    /// The messages Akoe had correlated with the operation by native id, the
    /// evidence it showed beside it (§FS-sending.3).
    pub evidence: Vec<NativeId>,
}

/// One operation of the ledger (§AR-ledger.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationRecord {
    /// Its number, per account, increasing.
    pub number: OperationNumber,
    /// Reply or send.
    pub kind: OperationKind,
    /// Its state.
    pub state: OperationState,
    /// The conversation it goes into, which every operation names.
    pub conversation: ConversationKey,
    /// Its descriptor's generation: a reply's, or a `--reply-to` send's.
    pub generation: Option<Generation>,
    /// A send's caller key.
    pub key: Option<CallerKey>,
    /// For a reply or a `--reply-to` send, the stream unit it came through;
    /// for a chat send, the unit its message joined once accepted. None for a
    /// native thread, whose one unit is the thread (§AR-store.3).
    pub unit: Option<UnitKey>,
    /// The hash of the request's identity, which the lookup matches.
    pub identity: IdentityHash,
    /// The frozen payload; none once a purge took it (§AR-store.5).
    pub payload: Option<Payload>,
    /// The frozen bytes the attempt submits; none once purged.
    pub frozen: Option<Vec<u8>>,
    /// The native id Akoe assigned before submission, such as a `Message-ID`.
    pub native_id: Option<NativeId>,
    /// The network's own id, where the acceptance returned one.
    pub network_id: Option<NativeId>,
    /// Who asked.
    pub caller: Caller,
    /// Why it ended `rejected` or `unknown`; for the caller, never a log.
    pub diagnosis: Option<String>,
    /// A person's finding, on an `unknown` operation.
    pub resolution: Option<Resolution>,
    /// The generation its acceptance, or a finding of `sent`, advanced the
    /// conversation to (§AR-ledger.5).
    pub advanced_to: Option<Generation>,
    /// When it was admitted.
    pub admitted_at: Timestamp,
    /// When it was marked `attempting`.
    pub attempted_at: Option<Timestamp>,
    /// When its outcome was recorded.
    pub outcome_at: Option<Timestamp>,
}

impl OperationRecord {
    /// A person's finding, if any.
    pub fn finding(&self) -> Option<Finding> {
        self.resolution.as_ref().map(|r| r.finding)
    }

    /// Whether it blocks every other operation on its conversation
    /// (§AR-ledger.2 step 4).
    pub fn blocks(&self) -> bool {
        self.state.blocks(self.finding())
    }

    /// Whether it uses its generation (§AR-ledger.2 step 6).
    pub fn uses_generation(&self) -> bool {
        self.state.uses_generation(self.finding())
    }

    /// The frozen bytes with the native id, as the attempt submits them.
    pub fn frozen(&self) -> Option<Frozen> {
        self.frozen.as_ref().map(|bytes| Frozen {
            bytes: bytes.clone(),
            native_id: self.native_id.clone(),
        })
    }

    /// Its words: a reply's text or a send's body, while the payload is held.
    pub fn words(&self) -> Option<String> {
        match self.payload.as_ref()? {
            Payload::Reply { text } => Some(text.trim().to_owned()),
            Payload::Send(p) => Some(p.body.clone()),
        }
    }

    /// Its label, for a send that carries one.
    pub fn label(&self) -> Option<&str> {
        match self.payload.as_ref()? {
            Payload::Send(p) => p.label.as_deref(),
            Payload::Reply { .. } => None,
        }
    }

    /// Whether it is a chat send, which joins a unit once accepted
    /// (§FS-sending.7): a send with no descriptor, into a stream.
    pub fn is_stream_send(&self, on_stream: bool) -> bool {
        on_stream && self.kind == OperationKind::Send && self.generation.is_none()
    }
}
