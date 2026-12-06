//! Every method's request, and the [`Call`] trait that ties it to its socket
//! and its answer (§AR-rpc.2).
//!
//! A client builds the request type for its method and calls
//! [`crate::Client::call`]; `akoed` decodes a [`Request`] and answers with the
//! request type's [`Call::Answer`]. The clients hold no rule: a descriptor and
//! a row key are passed on as they stand, and `akoed` reads them
//! (§AR-rpc.2.2, §AR-forge.4).

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use akoe_model::payload::SendPayload;
use akoe_model::{
    AccountName, CallerKey, ConversationId, DescriptorError, Finding, GapId, OperationNumber,
    ProjectName, ReplyDescriptor, ScopeName,
};

use crate::answer_admin::{FilesAnswer, PairAnswer, ReloadAnswer, ResetIdentityAnswer, UnitDone};
use crate::answer_read::{
    AttentionAnswer, ConfigShowAnswer, ConfigSourcesAnswer, MessagesAnswer, OperationAnswer,
    StatusAnswer, ThreadAnswer, WaitAnswer,
};
use crate::answer_send::{ReplyAnswer, SendAnswer};
use crate::socket::{Method, Socket};
use crate::views::{Cursor, Done};

/// A method's request type: its method, hence its socket, and its answer.
pub trait Call: Serialize + DeserializeOwned + Clone + Into<Request> {
    /// The method.
    const METHOD: Method;
    /// What `akoed` answers it with, inside `{"ok": …}`.
    type Answer: Serialize + DeserializeOwned;

    /// The one socket that answers it.
    fn socket() -> Socket {
        Self::METHOD.socket()
    }
}

macro_rules! calls {
    ($($(#[doc = $doc:literal])* $variant:ident($req:ident) => $answer:ty;)*) => {
        /// Any request, as `akoed` decodes it (§AR-rpc.1).
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(tag = "method", rename_all = "kebab-case")]
        pub enum Request {
            $($(#[doc = $doc])* $variant($req),)*
        }

        impl Request {
            /// The request's method.
            pub fn method(&self) -> Method {
                match self {
                    $(Request::$variant(_) => Method::$variant,)*
                }
            }
        }

        $(
            impl From<$req> for Request {
                fn from(r: $req) -> Self {
                    Request::$variant(r)
                }
            }

            impl Call for $req {
                const METHOD: Method = Method::$variant;
                type Answer = $answer;
            }
        )*
    };
}

calls! {
    /// `messages`.
    Messages(MessagesRequest) => MessagesAnswer;
    /// `thread`.
    Thread(ThreadRequest) => ThreadAnswer;
    /// `operation`.
    Operation(OperationRequest) => OperationAnswer;
    /// `wait`.
    Wait(WaitRequest) => WaitAnswer;
    /// `status`.
    Status(StatusRequest) => StatusAnswer;
    /// `attention`.
    Attention(AttentionRequest) => AttentionAnswer;
    /// `config-show`.
    ConfigShow(ConfigShowRequest) => ConfigShowAnswer;
    /// `config-sources`.
    ConfigSources(ConfigSourcesRequest) => ConfigSourcesAnswer;
    /// `reply`.
    Reply(ReplyRequest) => ReplyAnswer;
    /// `send`.
    Send(SendRequest) => SendAnswer;
    /// `settle`.
    Settle(SettleRequest) => Done;
    /// `pair`.
    Pair(PairRequest) => PairAnswer;
    /// `retire`.
    Retire(RetireRequest) => UnitDone;
    /// `purge`.
    Purge(PurgeRequest) => UnitDone;
    /// `resolve`.
    Resolve(ResolveRequest) => Done;
    /// `ack-gap`.
    AckGap(AckGapRequest) => Done;
    /// `reset-identity`.
    ResetIdentity(ResetIdentityRequest) => ResetIdentityAnswer;
    /// `backup`.
    Backup(BackupRequest) => FilesAnswer;
    /// `restore`.
    Restore(RestoreRequest) => FilesAnswer;
    /// `release-restore`.
    ReleaseRestore(ReleaseRestoreRequest) => Done;
    /// `reload`.
    Reload(ReloadRequest) => ReloadAnswer;
}

/// `messages`: the units in a source's scope (§AR-rpc.2.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagesRequest {
    /// The block's account.
    pub account: AccountName,
    /// The block's scope.
    pub scope: ScopeName,
}

/// `thread`: a thread, or a unit's or stream's whole stream (§FS-interfaces.4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRequest {
    /// The account.
    pub account: AccountName,
    /// A thread's, unit's or stream's id.
    pub conversation: ConversationId,
}

/// `operation`: an operation and its evidence (§FS-interfaces.4.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationRequest {
    /// The account.
    pub account: AccountName,
    /// By number, or by caller key.
    #[serde(flatten)]
    pub which: OperationRef,
}

/// How `operation` names one: `"number": 41` or `"key": "…"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OperationRef {
    /// By number.
    Number(OperationNumber),
    /// By caller key: the newest operation with it (§FS-interfaces.4.3).
    Key(CallerKey),
}

/// `wait`: one observation, and what moved after the cursor (§FS-interfaces.4.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitRequest {
    /// The account.
    pub account: AccountName,
    /// The cursor the caller kept.
    pub after: Cursor,
}

/// `status`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusRequest {}

/// `attention` (§AR-rpc.2.4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionRequest {}

/// `config-show` (§FS-interfaces.7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigShowRequest {}

/// `config-sources` (§AR-forge.5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigSourcesRequest {}

/// `reply`: ephor's reply, through `akoe-forge` (§AR-forge.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyRequest {
    /// The block's account.
    pub account: AccountName,
    /// ephor's `target`: the descriptor as it stands, which `akoed` reads
    /// (§AR-forge.4).
    pub target: serde_json::Value,
    /// ephor's `text`.
    pub text: String,
}

/// `send`: `akoe send` (§FS-interfaces.4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendRequest {
    /// `--account`.
    pub account: AccountName,
    /// `--as`: provenance, never identity.
    #[serde(rename = "as")]
    pub as_project: ProjectName,
    /// `--key`.
    pub key: CallerKey,
    /// `--to`, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<String>,
    /// `--cc`, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cc: Vec<String>,
    /// `--subject`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// `--label`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The body file's contents.
    pub body: String,
    /// `--reply-to`: the descriptor as it stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<serde_json::Value>,
}

impl SendRequest {
    /// The payload admission freezes, its descriptor read and its version
    /// checked (§AR-ledger.1, §AR-forge.4).
    pub fn payload(&self) -> Result<SendPayload, DescriptorError> {
        Ok(SendPayload {
            to: self.to.clone(),
            cc: self.cc.clone(),
            subject: self.subject.clone(),
            label: self.label.clone(),
            body: self.body.clone(),
            reply_to: self
                .reply_to
                .as_ref()
                .map(ReplyDescriptor::from_value)
                .transpose()?,
        })
    }
}

/// `settle`: put one unit away at its network (§AR-rpc.2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleRequest {
    /// The block's account.
    pub account: AccountName,
    /// The block's scope.
    pub scope: ScopeName,
    /// The unit's reported id.
    pub conversation: ConversationId,
}

/// `pair`: pair and activate an account (§FS-privacy.1, §FS-record.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    /// The account.
    pub account: AccountName,
}

/// What `retire` and `purge` act on: an account and a unit's id, or ephor's
/// row key passed on unparsed (§AR-rpc.2.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UnitTarget {
    /// An account and a unit's id.
    Unit {
        /// The account.
        account: AccountName,
        /// The unit's id.
        unit: ConversationId,
    },
    /// `<provider>:<id>`, as ephor shows it.
    Row {
        /// The row key.
        row: String,
    },
}

/// `retire` (§FS-record.4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetireRequest {
    /// The unit.
    #[serde(flatten)]
    pub target: UnitTarget,
}

/// `purge` (§FS-record.4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurgeRequest {
    /// The unit.
    #[serde(flatten)]
    pub target: UnitTarget,
}

/// `resolve`: a person's finding on an `unknown` (§AR-ledger.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolveRequest {
    /// The account.
    pub account: AccountName,
    /// The operation.
    pub operation: OperationNumber,
    /// `sent` or `not-sent`.
    pub finding: Finding,
}

/// `ack-gap` (§FS-record.3.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AckGapRequest {
    /// The account.
    pub account: AccountName,
    /// The gap.
    pub gap: GapId,
    /// `--receipt <days>`: how long `akoe:attention` lists the receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_days: Option<u32>,
}

/// `reset-identity` (§FS-names.4.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetIdentityRequest {
    /// The account.
    pub account: AccountName,
}

/// `backup` (§FS-record.2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRequest {
    /// The directory the copy is written to.
    pub directory: PathBuf,
}

/// `restore` (§FS-record.2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreRequest {
    /// The directory the copy is read from.
    pub directory: PathBuf,
}

/// `release-restore` (§FS-record.2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseRestoreRequest {
    /// The account.
    pub account: AccountName,
}

/// `reload`: apply a changed configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReloadRequest {}
