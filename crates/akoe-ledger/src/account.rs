//! What the ledger needs to know of the account it admits for: its identity,
//! its network's facts, its lease and its configuration (§AR-ledger.2,
//! §AR-overview.3).
//!
//! The account's actor builds it from the configuration and its adapter, and
//! sets the lease from its keeper's [`akoe_net::lease::Lease`] before each
//! admission.

use akoe_model::{AccountName, AccountUuid, Network, PersonId, ProjectName};
use akoe_net::facts::NetworkFacts;

/// One account, as admission reads it (§AR-ledger.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Its name, which notes and log lines carry.
    pub name: AccountName,
    /// Its internal UUID; a descriptor naming another is refused
    /// (§AR-forge.4).
    pub uuid: AccountUuid,
    /// Its network's facts: whether it can send, reader or keeper
    /// (§AR-networks.2).
    pub facts: NetworkFacts,
    /// Whether a keeper holds its lease now; read only for a keeper
    /// (§AR-ledger.2 step 3).
    pub lease_held: bool,
    /// The projects allowed to `akoe send` through it (§FS-sending.8).
    pub senders: Vec<ProjectName>,
    /// Whether it answers ephor's replies (§FS-sending.8).
    pub replies: bool,
    /// The record quota in bytes, where it declares one (§AR-store.5).
    pub quota: Option<u64>,
    /// Its own verified identity, which a message is from.
    pub from: PersonId,
    /// Every identity of the owner's (§FS-names.4.2).
    pub owner: Vec<PersonId>,
    /// What an accepted operation owes afterwards (§AR-ledger.3).
    pub filing: Filing,
}

/// The follow-ups an accepted mail operation owes (§AR-ledger.3,
/// §FS-sending.11).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filing {
    /// The Sent folder a copy is filed into, unless the server files submitted
    /// mail itself, as Gmail does.
    pub sent_folder: Option<String>,
    /// Whether a label is applied at the server, which only Gmail does; on an
    /// ordinary IMAP server the label is Akoe's record alone.
    pub server_labels: bool,
}

impl Account {
    /// Whether its conversations are streams rather than mail threads.
    pub fn on_stream(&self) -> bool {
        self.facts.network != Network::Mail
    }

    /// Whether admission's Vouch step refuses: a keeper without its lease
    /// (§AR-ledger.2 step 3).
    pub fn cannot_vouch(&self) -> bool {
        self.facts.shape == akoe_model::network::Shape::Keeper && !self.lease_held
    }
}
