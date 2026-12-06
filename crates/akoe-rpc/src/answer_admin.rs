//! The admin socket's answers, and `pair`'s progress and prompts
//! (§AR-rpc.2, §FS-privacy.1, §FS-record.7.2).
//!
//! `pair` streams: `akoed` writes `{"progress": …}` lines, each a QR payload, a
//! pairing code, a prompt or the activation's choices, and the client answers a
//! prompt or a choice with one `{"answer": …}` line. No choice takes effect
//! before the person confirms, and the final answer is the verified identity
//! and the scope confirmed (§AR-rpc.2).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use akoe_model::{AccountName, ConversationId, IdentityEpoch, PersonId, Scope};

/// One progress line of `pair` (§AR-rpc.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PairProgress {
    /// A QR payload to show.
    Qr {
        /// The payload.
        payload: String,
    },
    /// A pairing code to type on the phone.
    Code {
        /// The code.
        code: String,
    },
    /// A question the person answers with text; `secret` for a password,
    /// which the client does not echo. Answered with [`PairReply::Text`].
    Prompt {
        /// The question.
        question: String,
        /// Whether to hide what is typed.
        secret: bool,
    },
    /// One activation choice; answered with [`PairReply::Chosen`].
    Choice(Choice),
    /// The scope as chosen, to confirm; answered with [`PairReply::Confirm`].
    Confirm {
        /// The scope that would be written.
        scope: Scope,
        /// What it leaves out, in words.
        leaves_out: Vec<String>,
    },
}

/// An activation choice, each option saying what it leaves out
/// (§FS-record.7, §FS-record.7.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// What is being chosen, such as `folders` or `mail scope`.
    pub topic: String,
    /// The options, the one offered first first.
    pub options: Vec<ChoiceOption>,
    /// Whether several may be chosen.
    pub multiple: bool,
}

/// One option of a choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
    /// Its id, which the answer names.
    pub id: String,
    /// What the person reads.
    pub label: String,
    /// What it leaves out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaves_out: Option<String>,
    /// Whether it is preselected.
    pub preselected: bool,
}

/// A client's answer to a `pair` prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PairReply {
    /// Text typed at a prompt.
    Text {
        /// The text.
        text: String,
    },
    /// The options chosen, by id.
    Chosen {
        /// Their ids.
        ids: Vec<String>,
    },
    /// The confirmation, or its refusal, which ends the pairing unchanged.
    Confirm {
        /// Whether the person confirmed.
        yes: bool,
    },
}

/// `pair`'s final answer (§AR-rpc.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairAnswer {
    /// The account.
    pub account: AccountName,
    /// The verified identity.
    pub identity: PersonId,
    /// The scope confirmed, as written to the configuration.
    pub scope: Scope,
}

/// `retire` and `purge`: done, naming the unit (§AR-rpc.2.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitDone {
    /// The account.
    pub account: AccountName,
    /// The unit retired or purged.
    pub unit: ConversationId,
}

/// `reset-identity`: the new epoch (§FS-names.4.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetIdentityAnswer {
    /// The account.
    pub account: AccountName,
    /// Its new identity epoch.
    pub epoch: IdentityEpoch,
}

/// `backup` and `restore`: the files written or restored (§FS-record.2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesAnswer {
    /// The files.
    pub files: Vec<PathBuf>,
}

/// `reload`: the accounts started, stopped and changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReloadAnswer {
    /// Started.
    pub started: Vec<AccountName>,
    /// Stopped.
    pub stopped: Vec<AccountName>,
    /// Changed.
    pub changed: Vec<AccountName>,
}
