//! The adapter traits: all the account's actor sees of a network
//! (§AR-networks.2, §AR-crates.1).
//!
//! An adapter either reads the network's history ([`Reader`]) or keeps a live
//! session ([`Keeper`]); one that can send is a [`Sender`], and only mail is a
//! [`Settler`]. Each is built on its network's library, and no library type
//! crosses these traits (§FS-interfaces.6). Their data is the model's, so the
//! cutter and the store read the same facts the adapters report.
//!
//! # How the traits are async
//!
//! The traits use the `async-trait` crate, and every future they return is
//! `Send`. The actor picks each account's adapter at runtime from the
//! configuration (mail, the fake network, later the keepers) and holds each
//! capability as a `Box<dyn …>` in an [`AdapterSet`]; native `async fn` in
//! traits is not dyn-compatible on Rust 1.96, so it would make the actor
//! generic over every combination of capabilities instead. The capabilities
//! are separate objects so the actor can move the sender into the attempt's
//! task and go on reading the account meanwhile (§AR-ledger.3). The cost is
//! one boxed future per network call, which is nothing beside the round trip.

pub mod adapter;
pub mod cache;
pub mod conformance;
pub mod facts;
pub mod lease;
pub mod observation;
pub mod send;
pub mod settle;
pub mod sink;

pub use adapter::{Adapter, AdapterSet, Keeper, Reader, Sender, Settler};
pub use cache::{CacheError, ReadCache, SelectedThread};
pub use facts::{EditReporting, NetworkFacts, WordsKept};
pub use lease::{ConnectionId, Frontier, Lease, LeaseStatus, MaxLeaseAge, MonoTime};
pub use observation::{Observation, ObservedConversation, ReadFailure, RoomFact, Venue, VenueFact};
pub use send::{Admitted, Attempt, FollowUp, FollowUpKind, Frozen, ReplyContext, Transient};
pub use settle::{Settle, ThreadRef};
pub use sink::{
    CommitError, EventInbox, EventSink, KeeperEvent, PendingEvent, SessionEnd, event_channel,
};
