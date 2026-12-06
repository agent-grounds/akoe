//! Admission, the attempt protocol, recovery and the generation
//! (§AR-ledger, §AR-crates.1).
//!
//! The ledger holds the rules and reaches the store and the adapter only
//! through traits, so it is tested without a network or a disk
//! (§AR-testing.2): the store as [`LedgerStore`], one transaction at a time,
//! which `akoed` implements over `akoe-store`'s SQLite file, and the network as
//! `akoe_net::Sender`.
//!
//! - [`admit`] runs admission in one transaction, its lookup before every
//!   refusal (§AR-ledger.2); a refusal writes nothing.
//! - [`mark`], one `attempt` of the sender and [`record`] are the attempt,
//!   bracketed by two transactions (§AR-ledger.3); [`attempt`] drives all three,
//!   and [`admit_and_attempt`] the whole request.
//! - [`recover`] settles what a crash left in flight and never resubmits
//!   (§AR-ledger.4).
//! - [`generation`] advances a conversation's generation once per fact
//!   (§AR-ledger.5), and [`resolve`] records a person's finding (§AR-ledger.6).
//! - [`follow_up`] repeats what an accepted operation still owes, never by
//!   sending again (§AR-ledger.3).
//!
//! The state rules are the model's (`akoe_model::OperationState`), and every
//! refusal is an `akoe_model::diagnosis::Refusal`. Log lines carry an account,
//! a conversation key, an operation number and a word, never content
//! (§AR-overview.6).

mod account;
mod admission;
mod answer;
mod attempt;
mod error;
pub mod follow_up;
pub mod generation;
mod joiners;
mod lookup;
mod record;
mod recovery;
mod request;
mod resolve;
mod stale;
mod store;

pub use account::{Account, Filing};
pub use admission::{admit, refusal_of_descriptor};
pub use answer::{Answer, Note};
pub use attempt::{
    Clock, KillPoint, KillSwitch, NoKill, admit_and_attempt, attempt, mark, record, record_with,
};
pub use error::{LedgerError, ResolveError};
pub use joiners::Joiners;
pub use record::{Caller, OperationRecord, Resolution};
pub use recovery::{Recovered, recover};
pub use request::{Admission, Asked, Refused, Request};
pub use resolve::{Resolved, resolve};
pub use store::{
    ConversationRow, FollowUpId, FollowUpRow, GenerationFact, LedgerStore, LedgerTx, ObservedRow,
    OwnMessage, StoreError,
};
