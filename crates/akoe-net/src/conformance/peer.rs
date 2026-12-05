//! What the conformance kit asks of an adapter crate: the adapter under test
//! and a scripted peer it can steer and read back (§AR-testing.3).
//!
//! The peer stands where the network would. For mail it is `akoe-testkit`'s
//! scripted IMAP and SMTP servers, which log every command; for the fake
//! network, its own script. The kit never reaches past this trait, so it holds
//! for every network alike, and an adapter crate writes one implementation.

use std::time::Duration;

use crate::adapter::AdapterSet;
use crate::cache::ReadCache;
use crate::send::{Admitted, FollowUpKind};
use akoe_model::{NativeId, OperationNumber, Outcome, Scope};

/// A point of a send's exchange where the scripted peer fails it
/// (§AR-networks.2). Each network's exchange has some of these points; the
/// peer says which it can script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SendFault {
    /// The peer refuses the connection, so nothing is sent.
    Unreachable,
    /// The greeting, TLS or authentication fails, before any part of the
    /// message is sent.
    Handshake,
    /// The peer definitively refuses the destination before the message, as
    /// SMTP's 550 to `RCPT TO`.
    Destination,
    /// The peer took the message and definitively refused it, as a 550 to its
    /// data.
    Content,
    /// The connection breaks while the message is being sent.
    Transfer,
    /// The message is complete and the connection resets before the peer
    /// answers.
    Reset,
    /// The message is complete and the peer never answers; the adapter's own
    /// timeout ends the attempt.
    Silence,
}

impl SendFault {
    /// Every point, in the order of the exchange.
    pub const ALL: [SendFault; 7] = [
        SendFault::Unreachable,
        SendFault::Handshake,
        SendFault::Destination,
        SendFault::Content,
        SendFault::Transfer,
        SendFault::Reset,
        SendFault::Silence,
    ];

    /// How §AR-networks.2 classifies a failure here: `rejected` before any
    /// byte of the message could reach the network, or when the network
    /// definitively refused it; `unknown` after that point without an
    /// acknowledgement (§FS-sending.2).
    pub fn outcome(self) -> Outcome {
        match self {
            SendFault::Unreachable
            | SendFault::Handshake
            | SendFault::Destination
            | SendFault::Content => Outcome::Rejected,
            SendFault::Transfer | SendFault::Reset | SendFault::Silence => Outcome::Unknown,
        }
    }

    /// Whether the message reached the peer before the fault, so the peer
    /// counts it as one submission.
    pub fn submits(self) -> bool {
        !matches!(
            self,
            SendFault::Unreachable | SendFault::Handshake | SendFault::Destination
        )
    }
}

/// How the peer meets the next submission (§AR-networks.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SendPlay {
    /// The peer takes the message and acknowledges it.
    Accept,
    /// The exchange fails at this point.
    Fail(SendFault),
}

impl SendPlay {
    /// Every play the kit tries: acceptance, then each fault.
    pub fn all() -> impl Iterator<Item = SendPlay> {
        std::iter::once(SendPlay::Accept).chain(SendFault::ALL.into_iter().map(SendPlay::Fail))
    }

    /// The outcome the attempt must report.
    pub fn outcome(self) -> Outcome {
        match self {
            SendPlay::Accept => Outcome::Accepted,
            SendPlay::Fail(f) => f.outcome(),
        }
    }

    /// How many submissions the peer counts for one attempt: one where the
    /// message reached it, none where the exchange failed before.
    pub fn submissions(self) -> usize {
        match self {
            SendPlay::Accept => 1,
            SendPlay::Fail(f) => usize::from(f.submits()),
        }
    }
}

/// A keeper session the peer plays next (§AR-networks.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scene {
    /// The session connects and catches up; the network answers the keeper's
    /// harmless exchange on the receiving connection, delivers what
    /// [`ScriptedPeer::deliver`] placed, answers again; then the connection
    /// closes.
    Healthy,
    /// The session connects and catches up, and its receiving connection never
    /// answers: only a probe on another connection, or the library's local
    /// endpoint, does. Then the connection closes.
    Silent,
}

/// An adapter's scripted peer, as the conformance kit drives it
/// (§AR-testing.3). The kit reads the adapter's facts to know which checks
/// apply; a method the facts call for and the peer does not script fails the
/// check rather than skipping it.
pub trait ScriptedPeer: Send {
    /// The adapter under test, freshly built over this peer, as the actor
    /// would hold it.
    fn adapter(&mut self) -> AdapterSet;

    /// Everything the adapter did at the peer that a contact or another of the
    /// owner's clients could see, in order: a read receipt, typing, presence,
    /// a reaction, a `\Seen` flag, a label or flag, a `SELECT` or `STORE`
    /// (§FS-record.5). A delivery acknowledgement the protocol requires is
    /// not one of them.
    fn visible_acts(&self) -> Vec<String>;

    /// How long the kit waits after an act before reading the peer's log, so a
    /// late act from a background task still shows.
    fn quiet(&self) -> Duration {
        Duration::from_millis(100)
    }

    /// How long one attempt, read or session may take before the kit calls it
    /// hung.
    fn deadline(&self) -> Duration {
        Duration::from_secs(30)
    }

    /// An operation for the adapter to render, numbered `number`, whose
    /// payload differs from every other number's. `None` where the peer
    /// scripts no sending.
    fn admitted(&self, number: OperationNumber) -> Option<Admitted> {
        let _ = number;
        None
    }

    /// Scripts how the peer meets the next submission; false where the
    /// exchange has no such point.
    fn script_send(&mut self, play: SendPlay) -> bool {
        let _ = play;
        false
    }

    /// The message submissions the peer has received so far.
    fn submissions(&self) -> usize {
        0
    }

    /// The id the peer gave its latest acknowledgement, which an `Accepted`
    /// attempt must carry; `None` where the network returns none.
    fn acknowledged_send(&self) -> Option<NativeId> {
        None
    }

    /// The follow-ups an accepted operation of this network owes, each tried
    /// once after an acceptance (§AR-ledger.3).
    fn follow_ups(&self) -> Vec<FollowUpKind> {
        Vec::new()
    }

    /// For a reader, the scope a read covers.
    fn scope(&self) -> Option<Scope> {
        None
    }

    /// For a reader, a cache to read with, empty or filled as the peer needs.
    fn cache(&mut self) -> Option<Box<dyn ReadCache>> {
        None
    }

    /// Places inbound messages, unread, at the peer for the next read or the
    /// next healthy session, and returns their native ids.
    fn deliver(&mut self) -> Vec<NativeId> {
        Vec::new()
    }

    /// For a keeper, scripts the next session; false where the peer cannot
    /// play `scene`.
    fn script_session(&mut self, scene: Scene) -> bool {
        let _ = scene;
        false
    }

    /// The messages the peer saw acknowledged as delivered, in order.
    fn delivery_acks(&self) -> Vec<NativeId> {
        Vec::new()
    }
}
