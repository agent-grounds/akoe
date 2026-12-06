//! The cutter: which episode or exchange a stream message joins, and when a
//! unit closes (§AR-crates.1, §FS-names.1.5, §FS-names.1.6).
//!
//! Pure rules with the time passed in and no I/O. The account's actor hands the
//! cutter a stream's records ([`Stream`]), the time and how far the account
//! vouches ([`Moment`]), and the scope's start date and the room's attention
//! mode ([`Reading`]), and commits the membership it returns with the record
//! (§AR-store.2.1):
//!
//! - [`Stream::record`] places each message first observed: it joins the open
//!   episode, or opens the next one after a close; in a room read `addressed`
//!   only native addressing of the owner opens an exchange, and the owner's
//!   answer brings in the room messages since the previous answer
//!   (§FS-names.1.6). Membership is written once and never revised.
//! - [`Stream::check`] seals the open unit when the close rule holds as far as
//!   Akoe vouches (`closed`), or when the room's mode (`mode`) or the scope
//!   holding the stream (`scope`) changed, which is not a natural close
//!   (§FS-names.6).
//!
//! It gives no unit to a message dated before the start date (§FS-record.7),
//! nor to a channel message the reader marked as a native thread's root or
//! broadcast reply (`akoe_model::message::ThreadMark`), and it reads a
//! message's addressing against the owner's identities, never its words
//! ([`Owner::message`]). Its fake-clock fixtures, in `tests/`, play
//! §AR-testing.2.

mod close;
pub mod cut;
pub mod reading;
pub mod record;
pub mod stream;

pub use cut::{Cut, Join, Placement, Sealed};
pub use reading::{DEFAULT_QUIET, Moment, Reading};
pub use record::{Message, Owner, OwnerReaction, Recorded, Unit};
pub use stream::{Stream, StreamError};
