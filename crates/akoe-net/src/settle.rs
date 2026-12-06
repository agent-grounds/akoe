//! What settle hands the mail adapter, and its three answers
//! (§AR-networks.2, §AR-networks.4).
//!
//! Settle happens at the network or not at all; it is no operation and writes
//! nothing to Akoe's record (§AR-overview.4.3).

use akoe_model::diagnosis::SettleRefusal;
use akoe_model::mail::MailLocation;
use akoe_model::{ConversationKey, NativeId};

/// The thread to put away (§AR-networks.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRef {
    /// Its conversation's key.
    pub conversation: ConversationKey,
    /// Every `Message-ID` the record holds for it, for a `UID SEARCH HEADER`
    /// where the index lacks a row.
    pub message_ids: Vec<NativeId>,
    /// Where the mail index holds its messages; the adapter trusts a location
    /// only under the folder's current UIDVALIDITY.
    pub indexed: Vec<MailLocation>,
    /// The archive folder of the request's own scope, which the thread is
    /// moved into, or `None` where that scope reads none (§FS-interfaces.3.3.1).
    pub archive: Option<String>,
}

/// How settle ended (§AR-rpc.2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settle {
    /// The server took the move, or the thread was already archived.
    Settled,
    /// Definite, and nothing moved.
    Refused(SettleRefusal),
    /// The move did not finish; asking again finishes it.
    Failed(String),
}
