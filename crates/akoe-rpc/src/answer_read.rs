//! The read socket's answers (§AR-rpc.2, §FS-interfaces.4.2–4.4).
//!
//! Each answer is decided in `akoed`; where `akoe` exits by an answer, the rule
//! is a method here, so the exit is the protocol's and not the client's
//! (§FS-interfaces.4).

use serde::{Deserialize, Serialize};

use akoe_model::scope::RoomMode;
use akoe_model::{
    AccountName, CalendarDate, CallerKey, ConversationId, Finding, GapId, Interval, NativeId,
    Network, OperationKind, OperationNumber, OperationState, Outcome, ProjectName, Room, Scope,
    TimePrecision, Timestamp,
};

use crate::exit;
use crate::views::{Cursor, GapView, MergeView, ThreadUnit, UnitView};

/// `messages`: the units in scope (§AR-rpc.2.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagesAnswer {
    /// The finest step the network's times carry, by which `akoe-forge`
    /// keeps `when` unique per author (§AR-forge.2).
    pub precision: TimePrecision,
    /// The units.
    pub units: Vec<UnitView>,
}

/// `thread` (§FS-interfaces.4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadAnswer {
    /// The thread's or stream's id.
    pub conversation: ConversationId,
    /// The thread, or every unit of the stream, closed and retired included.
    pub units: Vec<ThreadUnit>,
    /// The issued ids merged with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<MergeView>,
}

/// `operation`: the recorded operation, or a restore's hold
/// (§FS-interfaces.4.3, §FS-record.2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OperationAnswer {
    /// The operation the ledger holds, boxed as the larger of the two.
    Recorded(Box<OperationView>),
    /// A number or key a restored ledger lacks, on an account not yet released.
    Held(RestoreHold),
}

/// An operation and its evidence (§AR-ledger.1, §FS-interfaces.4.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationView {
    /// Its number.
    pub number: OperationNumber,
    /// Reply or send.
    pub kind: OperationKind,
    /// Its state.
    pub state: OperationState,
    /// Its outcome, once it has one: `null` while it is admitted or being
    /// attempted (§FS-interfaces.4.3.1).
    #[serde(default)]
    pub outcome: Option<Outcome>,
    /// Its caller key, for a send.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<CallerKey>,
    /// The project it was sent `--as`.
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub as_project: Option<ProjectName>,
    /// The conversation it went into.
    pub conversation: ConversationId,
    /// A person's finding, on an `unknown`, as `"finding": "sent"` beside
    /// `found_at` and `found_by_uid` (§FS-sending.3's example).
    #[serde(default, flatten, skip_serializing_if = "Option::is_none")]
    pub finding: Option<FindingView>,
    /// The messages a read correlated with it by the native id Akoe set or
    /// the network returned, shown beside it and resolving nothing
    /// (§FS-sending.3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<NativeId>,
    /// When it was admitted.
    pub admitted_at: Timestamp,
    /// When it was marked `attempting`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempted_at: Option<Timestamp>,
    /// When its outcome was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome_at: Option<Timestamp>,
    /// The native id Akoe assigned before submission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_id: Option<NativeId>,
    /// The network's id, where its acknowledgement carried one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_id: Option<NativeId>,
    /// What the attempt ended on, or the recovery's note (§AR-ledger.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A finding, when and by whom it was recorded (§AR-ledger.6); its fields sit
/// in the operation's own object (§FS-sending.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingView {
    /// `sent` or `not-sent`.
    pub finding: Finding,
    /// When it was recorded.
    #[serde(rename = "found_at")]
    pub at: Timestamp,
    /// The uid that recorded it.
    #[serde(rename = "found_by_uid")]
    pub by_uid: u32,
}

/// The restore hold's `unknown` (§FS-record.2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreHold {
    /// Always `null`: the ledger holds no such operation.
    pub operation: Option<OperationNumber>,
    /// Always `unknown`.
    pub outcome: Outcome,
    /// The note naming the copy.
    pub note: String,
    /// The copy's date.
    pub copy: CalendarDate,
}

impl OperationAnswer {
    /// `akoe operation`'s exit: 0 accepted or found sent, 3 rejected or found
    /// not sent, 6 an `unknown` with no finding or a hold (§FS-interfaces.4.3).
    /// An operation still admitted or attempting has no outcome yet: 6.
    pub fn exit_code(&self) -> u8 {
        let OperationAnswer::Recorded(op) = self else {
            return exit::UNKNOWN;
        };
        match (op.state, op.finding.as_ref().map(|f| f.finding)) {
            (OperationState::Accepted, _) | (OperationState::Unknown, Some(Finding::Sent)) => {
                exit::OK
            }
            (OperationState::Rejected, _) | (OperationState::Unknown, Some(Finding::NotSent)) => {
                exit::REJECTED
            }
            _ => exit::UNKNOWN,
        }
    }
}

/// `wait` (§FS-interfaces.4.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitAnswer {
    /// The new cursor.
    pub cursor: Cursor,
    /// The units that moved after the cursor.
    pub conversations: Vec<ConversationId>,
    /// Whether a message from someone other than the owner was first observed
    /// after the cursor.
    #[serde(default)]
    pub inbound: bool,
    /// Whether the cursor could not be compared, as one from before a restore.
    #[serde(default)]
    pub incomparable: bool,
}

impl WaitAnswer {
    /// `akoe wait`'s exit: 0 to look, 75 for nothing new.
    pub fn exit_code(&self) -> u8 {
        if self.inbound || self.incomparable {
            exit::OK
        } else {
            exit::NOTHING_NEW
        }
    }
}

/// `status`: per account, whether it vouches and why not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusAnswer {
    /// Every account.
    pub accounts: Vec<AccountStatus>,
}

/// One account's status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountStatus {
    /// The account.
    pub account: AccountName,
    /// Its network.
    pub network: Network,
    /// Whether it vouches now.
    pub vouches: bool,
    /// Why not, as the source's failure says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
    /// Its gaps.
    #[serde(default)]
    pub gaps: Vec<GapView>,
    /// Bytes the record holds.
    pub record_bytes: u64,
    /// The record quota, in bytes.
    pub quota_bytes: u64,
    /// Its `unknown` operations with no finding.
    #[serde(default)]
    pub unknown_operations: Vec<OperationNumber>,
    /// The copy's date, while restored and not released.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_from: Option<CalendarDate>,
}

/// `attention`: the items of `akoe:attention` (§AR-rpc.2.4, §AR-forge.7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionAnswer {
    /// The items; empty means there is no row.
    pub items: Vec<AttentionItem>,
    /// When an item last joined or left the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<Timestamp>,
}

impl AttentionAnswer {
    /// Whether any item asks for the person (§AR-forge.7).
    pub fn needs_response(&self) -> bool {
        self.items.iter().any(|i| i.asks)
    }
}

/// One item of the status row; no item carries a message's words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionItem {
    /// The account.
    pub account: AccountName,
    /// When it began.
    pub since: Timestamp,
    /// The command that resolves it.
    pub resolve: String,
    /// Whether it asks for the person; a receipt never does.
    pub asks: bool,
    /// What it is.
    #[serde(flatten)]
    pub what: AttentionWhat,
}

/// What an attention item is (§AR-rpc.2.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "item", rename_all = "kebab-case")]
pub enum AttentionWhat {
    /// An `unknown` operation with no finding.
    Operation {
        /// Its number.
        operation: OperationNumber,
        /// Reply or send.
        kind: OperationKind,
        /// For a reply, the ephor row whose saved send it is, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row: Option<String>,
    },
    /// A gap no person has acknowledged.
    Gap {
        /// The gap.
        gap: GapId,
        /// Its interval.
        interval: Interval,
    },
    /// Pairing trouble.
    Pairing {
        /// What is wrong, without content.
        trouble: String,
    },
    /// A record quota full, or past its warning level.
    Quota {
        /// The quota, in bytes.
        bytes: u64,
        /// Whether the record has reached the quota; false while it has only
        /// passed the warning level (§FS-interfaces.8.1).
        full: bool,
    },
    /// A restored account not yet released.
    Restored {
        /// The copy's date.
        copy: CalendarDate,
    },
    /// An account whose store did not open again at a `reload` or a
    /// `restore`; it cannot vouch until a later `reload` opens it.
    Unopened,
    /// An acknowledged gap's receipt.
    Receipt {
        /// The gap.
        gap: GapId,
        /// Its interval.
        interval: Interval,
        /// When the receipt leaves the list.
        until: Timestamp,
    },
}

/// `config-show` (§FS-interfaces.7, §FS-record.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigShowAnswer {
    /// Every account.
    pub accounts: Vec<AccountConfig>,
}

/// One account's configuration as Akoe applies it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountConfig {
    /// The account.
    pub account: AccountName,
    /// Its network.
    pub network: Network,
    /// Its declared scopes, with each confirmed start date.
    pub scopes: Vec<Scope>,
    /// Every room seen, with its attention mode.
    #[serde(default)]
    pub rooms_seen: Vec<RoomMode>,
    /// Native threads whose parent room could not be established.
    #[serde(default)]
    pub unsupported_threads: Vec<NativeId>,
    /// Its allowed senders.
    #[serde(default)]
    pub senders: Vec<ProjectName>,
    /// Whether `replies` is on.
    pub replies: bool,
    /// What its network cannot report, in words (§FS-record.6.3).
    #[serde(default)]
    pub cannot_report: Vec<String>,
    /// Every acknowledged gap.
    #[serde(default)]
    pub acknowledged_gaps: Vec<GapView>,
}

/// `config-sources` (§AR-forge.5): ephor's own shapes, as JSON to paste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigSourcesAnswer {
    /// The status.json blocks, in configuration order.
    pub sources: Vec<serde_json::Value>,
    /// The sources proposed as private.
    pub private_sources: Vec<String>,
    /// `{"me": [...]}`.
    pub fallback_sources: serde_json::Value,
    /// `{"me": [{"provider": "custom-status", …}]}`.
    pub providers: serde_json::Value,
    /// Every room seen, sorted, with the accounts that saw it.
    pub rooms_seen: Vec<RoomSeen>,
}

/// A room and the accounts that saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomSeen {
    /// The room, spelled as `messages` reports it.
    pub room: Room,
    /// The accounts.
    pub accounts: Vec<AccountName>,
}
