//! One SQLite file per account: the schema, migrations and every query, its
//! tables split into record and cache (§AR-store, §AR-crates.1).
//!
//! Nothing else in Akoe writes SQL: the account's actor holds the one open
//! [`Store`] of its account (§AR-overview.3) and works through typed calls on
//! a [`Tx`], one transaction each. The record cannot be rebuilt from the
//! network and is backed up (§AR-store.2, §AR-store.3); the cache can, and
//! deleting it changes no answer but the store's size, which the quota
//! counts, and the few others §FS-record.2.2 names (§AR-store.4,
//! §AR-store.5.1). Words are stored only where
//! the network keeps none, so a mail store holds none.
//!
//! It depends on the model alone, so the types it shares with the adapters
//! live there: `akoe_model::message` for what an adapter observed and
//! `akoe_model::mail::MailIndexRow` for the mail index, so the daemon can
//! implement `akoe_net::ReadCache` over it. Its log lines name keys, counts
//! and outcomes, never content (§FS-privacy.2.3).

mod account;
mod admission;
mod alias;
mod attention;
mod codec;
mod conversation;
mod edits;
mod error;
mod files;
mod followup;
mod frozen;
mod ledger;
mod ledger_rows;
mod mail_index;
mod members;
mod merge;
mod observed;
mod operation;
mod purge;
mod report;
mod schema;
mod schema_v1;
mod schema_v2;
mod schema_v3;
mod schema_v4;
mod store;
mod unit;

#[cfg(test)]
mod tests;

pub use account::{AccountRecord, IdentityCheck, RestoreRecord};
pub use admission::{Blocker, StaleFact};
pub use alias::AliasOutcome;
pub use attention::{AttentionRecord, GapRecord, TroubleKind, TroubleRecord};
pub use conversation::{ConversationRecord, ConversationVenue, Created, NewConversation};
pub use edits::EditRecorded;
pub use error::{Missing, PurgeRefusal, Result, StoreError};
pub use followup::{FollowUpId, FollowUpKind, FollowUpRecord};
pub use ledger::{NewOperation, Recovered};
pub use ledger_rows::NewestMail;
pub use members::{
    LabelledRecord, MemberRecord, Moved, ReactionRecord, SelectedRecord, TombstoneRecord,
};
pub use merge::{MergeRecord, Merged};
pub use observed::{NewMessage, ObservedId, Recorded};
pub use operation::{FindingRecord, OperationRecord};
pub use purge::Purged;
pub use report::{Resolved, UnitRecord};
pub use schema::{Migrated, SCHEMA_VERSION};
pub use store::{STORE_FILE, Store, Tx, quota_reached};
pub use unit::{NewUnit, UnitId};
