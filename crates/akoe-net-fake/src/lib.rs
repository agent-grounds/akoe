//! A scripted network implementing the adapter traits, for every test layer:
//! the ledger's unit tests, the daemon's, `akoed --features fake-network` in
//! the end-to-end tests, and the conformance kit's own run
//! (§AR-testing.2, §AR-testing.3, §AR-crates.1).
//!
//! A test pushes what the network will do onto the [`Script`] and reads back
//! what it saw:
//!
//! - the reader answers each read from [`Script::observations`], or else from
//!   the standing [`Script::mailbox`], and can be held mid-read;
//! - the sender answers each attempt with a scripted outcome, a fault it
//!   classifies by where it fell, or a hang the test releases, and counts
//!   every submission, so "one attempt is one submission" is checked by
//!   counting (§AR-networks.2);
//! - the keeper commits scripted events through the sink, numbers a
//!   connection per session, stamps its lease evidence with a clock the test
//!   moves, and acknowledges a message only after its commit returns
//!   (§AR-networks.3, §FS-record.3.5).
//!
//! With nothing scripted, a read finds the mailbox (empty at first), an
//! attempt is accepted, a settle is done and a follow-up succeeds. Inside
//! `akoed`, where a test cannot reach the script, the fake follows an account
//! directory instead ([`control`]): commands in, records out
//! (§AR-testing.4). [`FakePeer`] is the fake as the conformance kit's scripted
//! peer. Every fixture is synthetic (§FS-privacy.3).

mod cache;
pub mod control;
mod defects;
pub mod fixture;
mod headers;
mod hold;
mod keeper;
mod part;
mod peer;
mod script;

pub use cache::MemoryCache;
pub use hold::{Hold, Release, hold};
pub use peer::FakePeer;
pub use script::{Clock, Defect, KeeperStep, Play, Script};

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use akoe_model::network::Shape;
use akoe_model::time::TimePrecision;
use akoe_model::{NativeId, Network, Timestamp};
use akoe_net::conformance::SendFault;
use akoe_net::facts::{EditReporting, NetworkFacts, WordsKept};
use akoe_net::lease::MonoTime;
use akoe_net::send::{Attempt, Frozen};
use akoe_net::{AdapterSet, Keeper, Reader, Sender, Settler};

use part::FakePart;

/// A scripted network: a handle on its script, and the capabilities over it.
/// Clones share one script.
#[derive(Debug, Clone)]
pub struct FakeNetwork {
    script: Arc<Mutex<Script>>,
}

impl FakeNetwork {
    /// A network with `facts`, whose clock reads `now`.
    pub fn new(facts: NetworkFacts, now: Timestamp) -> Self {
        Self {
            script: Arc::new(Mutex::new(Script::new(facts, now))),
        }
    }

    /// A mail-like reader that can send and settle.
    pub fn mail(now: Timestamp) -> Self {
        Self::new(NetworkFacts::mail(true), now)
    }

    /// A chat network whose session Akoe keeps, such as a fake WhatsApp or
    /// Signal account: it can send, never settles, reports edits, deletions
    /// and reactions live, and keeps its words in the record
    /// (§AR-networks.1, §AR-networks.6).
    pub fn keeper(network: Network, now: Timestamp) -> Self {
        Self::new(
            NetworkFacts {
                network,
                shape: Shape::Keeper,
                can_send: true,
                can_settle: false,
                has_tasks: false,
                edits: EditReporting::Live,
                deletions: EditReporting::Live,
                reports_reactions: true,
                observes_attachments: true,
                issues_links: false,
                words: WordsKept::Record,
                precision: TimePrecision::Seconds,
            },
            now,
        )
    }

    /// The fake for an account of `network`: mail reads and settles, WhatsApp
    /// and Signal keep a session, Slack, Discord and Matrix read a cache
    /// (§AR-networks.1).
    pub fn for_network(network: Network, now: Timestamp) -> Self {
        match network {
            Network::Mail => Self::mail(now),
            Network::WhatsApp | Network::Signal => Self::keeper(network, now),
            Network::Slack | Network::Discord | Network::Matrix => {
                let precision = match network {
                    Network::Slack => TimePrecision::Micros,
                    _ => TimePrecision::Millis,
                };
                Self::new(
                    NetworkFacts {
                        network,
                        shape: Shape::Reader,
                        can_send: true,
                        can_settle: false,
                        has_tasks: false,
                        edits: EditReporting::Window(Duration::from_secs(7 * 24 * 3600)),
                        deletions: EditReporting::Window(Duration::from_secs(7 * 24 * 3600)),
                        reports_reactions: true,
                        observes_attachments: true,
                        issues_links: true,
                        words: WordsKept::Cache,
                        precision,
                    },
                    now,
                )
            }
        }
    }

    /// Follows the account directory `dir`: applies the commands a test
    /// appends there before every call, and appends what it saw
    /// (§AR-testing.4).
    pub fn follow(&self, dir: impl Into<std::path::PathBuf>) {
        self.script().control = Some(control::Control::new(dir));
    }

    /// The script, to push what comes next or read what was seen.
    pub fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The submissions made so far.
    pub fn submissions(&self) -> Vec<Frozen> {
        self.script().submissions.clone()
    }

    /// The submissions that reached the network so far.
    pub fn reached(&self) -> Vec<Frozen> {
        self.script().reached.clone()
    }

    /// The messages the keeper acknowledged to the network so far.
    pub fn acked(&self) -> Vec<NativeId> {
        self.script().acked.clone()
    }

    /// Moves the wall clock and the monotonic clock on by `d`.
    pub fn advance(&self, d: Duration) {
        self.script().advance(d);
    }

    /// The monotonic clock.
    pub fn mono(&self) -> MonoTime {
        self.script().mono
    }

    /// The next attempt is accepted, with the network's id where given.
    pub fn accept(&self, network_id: Option<NativeId>) {
        self.play(Play::Answer(Attempt::Accepted { network_id }));
    }

    /// The next attempt is definitively refused.
    pub fn reject(&self, why: &str) {
        self.play(Play::Answer(Attempt::Rejected {
            why: why.to_owned(),
        }));
    }

    /// The next attempt reaches the network and gets no acknowledgement.
    pub fn unknown(&self, why: &str) {
        self.play(Play::Answer(Attempt::Unknown {
            why: why.to_owned(),
        }));
    }

    /// The next attempt's exchange fails at `point`.
    pub fn fault(&self, point: SendFault) {
        self.play(Play::Fault(point));
    }

    /// The next attempt hangs until the returned release answers it; dropping
    /// the release answers `unknown`.
    pub fn hang(&self) -> Release<Attempt> {
        let (h, r) = hold();
        self.play(Play::Hang(h));
        r
    }

    /// The next read waits until the returned release lets it go on.
    pub fn hold_read(&self) -> Release<()> {
        let (h, r) = hold();
        self.script().read_holds.push_back(h);
        r
    }

    /// The next header read waits until the returned release lets it go
    /// on: released `true` it finishes, released `false` or dropped it does
    /// not.
    pub fn hold_headers(&self) -> Release<bool> {
        let (h, r) = hold();
        self.script().header_holds.push_back(h);
        r
    }

    /// Appends a step to the keeper's sessions.
    pub fn step(&self, step: KeeperStep) {
        self.script().keeper_steps.push_back(step);
    }

    fn play(&self, play: Play) {
        self.script().plays.push_back(play);
    }

    /// Every capability the facts allow, over this one script.
    pub fn adapter_set(&self) -> AdapterSet {
        let facts = self.script().facts.clone();
        let part = || FakePart {
            script: Arc::clone(&self.script),
        };
        AdapterSet {
            reader: (facts.shape == Shape::Reader).then(|| Box::new(part()) as Box<dyn Reader>),
            keeper: (facts.shape == Shape::Keeper).then(|| Box::new(part()) as Box<dyn Keeper>),
            sender: facts.can_send.then(|| Box::new(part()) as Box<dyn Sender>),
            settler: facts
                .can_settle
                .then(|| Box::new(part()) as Box<dyn Settler>),
        }
    }
}
