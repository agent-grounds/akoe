//! Akoe's shared vocabulary, with no I/O (§AR-crates.1).
//!
//! Every other crate codes against these types, which land first
//! (§AR-crates.2): the ids a source reports and the keys Akoe keeps
//! ([`ids`], [`name`], [`conversation`], [`issued`], [`room`]), generations
//! ([`generation`]), operations and their states and outcomes ([`operation`],
//! [`payload`]), the reply descriptor ([`descriptor`]), scopes and attention
//! modes ([`scope`]), units ([`unit`]), the network-agnostic facts of a message
//! that the cutter, the store and the adapters all handle ([`message`],
//! [`mail`]), time at a network's full precision ([`time`]) and the diagnoses
//! a caller is shown ([`diagnosis`]).
//!
//! Parsing and printing round-trip: every id prints in the one canonical form
//! it parses from, and a string in any other form is refused, so two accounts
//! never spell one thing two ways (§FS-names.3.1).

pub mod conversation;
pub mod descriptor;
pub mod diagnosis;
pub mod error;
pub mod generation;
pub mod ids;
pub mod issued;
pub mod mail;
pub mod message;
pub mod name;
pub mod network;
pub mod operation;
pub mod payload;
pub mod room;
pub mod scope;
pub mod time;
pub mod unit;

pub use conversation::{ConversationId, RowKey, UnitKey, UnitOrdinal};
pub use descriptor::{DESCRIPTOR_VERSION, DescriptorError, ReplyDescriptor};
pub use error::ParseError;
pub use generation::Generation;
pub use ids::{
    AccountUuid, CallerKey, ConversationKey, GapId, IdentityEpoch, NativeId, OperationNumber,
    PersonId, StreamId,
};
pub use issued::IssuedId;
pub use name::{AccountName, ProjectName, ProviderName, ScopeName};
pub use network::Network;
pub use operation::{Finding, OperationKind, OperationState, Outcome};
pub use room::Room;
pub use scope::{AttentionMode, Scope};
pub use time::{CalendarDate, Interval, TimePrecision, Timestamp};
pub use unit::{Reason, Seal, SealReason, UnitKind};
