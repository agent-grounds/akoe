//! What the fake network will do next, and what it saw (§AR-testing.2,
//! §AR-testing.3).
//!
//! Every queue is taken from the front, one entry per call. The sender takes
//! [`Script::plays`] before [`Script::attempts`], so a test may answer with
//! plain outcomes or script faults and hangs; the keeper commits
//! [`Script::keeper_events`] as they are and then plays
//! [`Script::keeper_steps`]. The records are the network's side: what an
//! attempt submitted and what reached the network, what was acknowledged, and
//! what a contact could have seen.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use akoe_model::diagnosis::Refusal;
use akoe_model::message::ObservedMessage;
use akoe_model::{NativeId, Scope, Timestamp};
use akoe_net::conformance::SendFault;
use akoe_net::facts::NetworkFacts;
use akoe_net::lease::MonoTime;
use akoe_net::observation::{Observation, ObservedConversation, ReadFailure, VenueFact};
use akoe_net::send::{Attempt, FollowUp, Frozen, Transient};
use akoe_net::settle::{Settle, ThreadRef};
use akoe_net::sink::KeeperEvent;

use crate::control::{Control, Record};
use crate::hold::Hold;

/// What the fake network will do next, and what it saw.
#[derive(Debug)]
pub struct Script {
    /// The facts every capability states.
    pub facts: NetworkFacts,
    /// The network's wall clock: an unscripted read completes at it.
    pub now: Timestamp,
    /// The monotonic clock a keeper stamps its lease evidence with
    /// (§FS-record.3.7); it moves with `now`.
    pub mono: MonoTime,
    /// The next reads' results, in order.
    pub observations: VecDeque<Result<Observation, ReadFailure>>,
    /// What every unscripted read finds, as a server holds it.
    pub mailbox: Vec<ObservedConversation>,
    /// Gates the next reads wait at before answering.
    pub read_holds: VecDeque<Hold<()>>,
    /// Gates the next header reads wait at: released `true` the read
    /// finishes, released `false` or dropped it does not.
    pub header_holds: VecDeque<Hold<bool>>,
    /// The next attempts' plays, taken before `attempts`.
    pub plays: VecDeque<Play>,
    /// The next attempts' outcomes, in order.
    pub attempts: VecDeque<Attempt>,
    /// The next renders' refusals, in order.
    pub render_refusals: VecDeque<Refusal>,
    /// The next settles' answers, in order.
    pub settles: VecDeque<Settle>,
    /// The next follow-ups' results, in order.
    pub follow_ups: VecDeque<Result<(), Transient>>,
    /// Gates the next follow-ups wait at before their result.
    pub follow_up_holds: VecDeque<Hold<()>>,
    /// The events the next keeper session commits as they are.
    pub keeper_events: VecDeque<KeeperEvent>,
    /// The steps keeper sessions play after `keeper_events`; a `Disconnect`
    /// ends one session and the rest wait for the next.
    pub keeper_steps: VecDeque<KeeperStep>,
    /// Whether a session whose steps ran out waits for more rather than
    /// ending.
    pub keep_open: bool,
    /// The rules the fake breaks on purpose, so a test can show the
    /// conformance kit catches each.
    pub defects: Vec<Defect>,
    /// Every submission an attempt made, in order.
    pub submissions: Vec<Frozen>,
    /// Every submission that reached the network, which a fault before any
    /// byte of the message leaves out.
    pub reached: Vec<Frozen>,
    /// Every follow-up asked for, in order.
    pub followed_up: Vec<FollowUp>,
    /// Every thread settle was asked for, in order.
    pub settled: Vec<ThreadRef>,
    /// Every scope a read was asked for, in order.
    pub observed: Vec<Scope>,
    /// Every message the keeper acknowledged to the network, in order.
    pub acked: Vec<NativeId>,
    /// Everything a contact or another client could have seen, in order.
    pub visible: Vec<String>,
    /// How many keeper sessions started; each numbers its connection by it.
    pub sessions: u64,
    /// Which clocks the fake reads: the scripted ones above, or the real ones.
    pub clock: Clock,
    pub(crate) control: Option<Control>,
    pub(crate) rendered: u64,
}

/// The clocks a fake network reads (§FS-record.3.7).
#[derive(Debug, Clone, Copy, Default)]
pub enum Clock {
    /// `now` and `mono` as the script holds them, moved only by the test.
    #[default]
    Scripted,
    /// The system's wall clock, and this monotonic clock, the one the
    /// account's actor measures its lease on, as in `akoed`.
    Real(fn() -> MonoTime),
}

impl Script {
    pub(crate) fn new(facts: NetworkFacts, now: Timestamp) -> Self {
        Self {
            facts,
            now,
            mono: MonoTime(Duration::ZERO),
            observations: VecDeque::new(),
            mailbox: Vec::new(),
            read_holds: VecDeque::new(),
            header_holds: VecDeque::new(),
            plays: VecDeque::new(),
            attempts: VecDeque::new(),
            render_refusals: VecDeque::new(),
            settles: VecDeque::new(),
            follow_ups: VecDeque::new(),
            follow_up_holds: VecDeque::new(),
            keeper_events: VecDeque::new(),
            keeper_steps: VecDeque::new(),
            keep_open: false,
            defects: Vec::new(),
            submissions: Vec::new(),
            reached: Vec::new(),
            followed_up: Vec::new(),
            settled: Vec::new(),
            observed: Vec::new(),
            acked: Vec::new(),
            visible: Vec::new(),
            sessions: 0,
            clock: Clock::Scripted,
            control: None,
            rendered: 0,
        }
    }

    /// The wall clock the fake reads.
    pub fn time(&self) -> Timestamp {
        match self.clock {
            Clock::Scripted => self.now,
            Clock::Real(_) => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|d| Timestamp::from_unix_nanos(d.as_nanos() as i128))
                .unwrap_or(self.now),
        }
    }

    /// The monotonic clock the fake stamps lease evidence with.
    pub fn mono_time(&self) -> MonoTime {
        match self.clock {
            Clock::Scripted => self.mono,
            Clock::Real(read) => read(),
        }
    }

    /// Records an attempt's submission, and whether it reached the network.
    pub(crate) fn submitted(&mut self, frozen: &Frozen, reached: bool) {
        self.submissions.push(frozen.clone());
        if reached {
            self.reached.push(frozen.clone());
        }
        self.record(Record::Submission {
            native_id: frozen.native_id.clone(),
            reached,
        });
    }

    /// Records a message acknowledged to the network.
    pub(crate) fn acknowledge(&mut self, message: NativeId) {
        self.record(Record::Ack {
            message: message.clone(),
        });
        self.acked.push(message);
    }

    /// Records something a contact could have seen.
    pub(crate) fn show(&mut self, act: &str) {
        self.record(Record::Visible {
            act: act.to_owned(),
        });
        self.visible.push(act.to_owned());
    }

    /// Moves both clocks on by `d`.
    pub fn advance(&mut self, d: Duration) {
        self.now = self.now.plus(d);
        self.mono = MonoTime(self.mono.0 + d);
    }

    pub(crate) fn has(&self, defect: Defect) -> bool {
        self.defects.contains(&defect)
    }
}

/// How the network meets one attempt (§AR-networks.2).
#[derive(Debug)]
pub enum Play {
    /// The network answers so; the message reached it.
    Answer(Attempt),
    /// The exchange fails at this point, and the fake classifies it by where
    /// the failure fell.
    Fault(SendFault),
    /// The message reached the network and no answer comes until the test
    /// releases the hold with one; a dropped release answers `unknown`.
    Hang(Hold<Attempt>),
}

/// One step of a keeper session (§AR-networks.2, §AR-networks.3).
#[derive(Debug)]
pub enum KeeperStep {
    /// The network delivers someone's message: `Received` is committed, then
    /// acknowledged to the network.
    Deliver {
        /// Its chat or group.
        venue: VenueFact,
        /// The message.
        message: ObservedMessage,
    },
    /// The owner's message from another client: `OwnSent`, then acknowledged.
    OwnSent {
        /// Its chat or group.
        venue: VenueFact,
        /// The message.
        message: ObservedMessage,
    },
    /// Any other event, committed as it is: an edit, a deletion, a reaction,
    /// a task, a gap or a person's alias.
    Event(KeeperEvent),
    /// The session caught up to the wall clock: a `Frontier` on its own
    /// connection.
    CatchUp,
    /// The session caught up to this position.
    CatchUpTo(Timestamp),
    /// The network answered the harmless exchange on the receiving
    /// connection: `Lease` evidence, stamped with the monotonic clock.
    Answer,
    /// A probe on another connection, or the library's local endpoint,
    /// answered: not evidence, so nothing is committed (§FS-record.3.2).
    Probe,
    /// Both clocks move on.
    Advance(Duration),
    /// The session waits until the test releases it.
    Pause(Hold<()>),
    /// The connection ends, with a reason that carries no content.
    Disconnect(String),
}

/// A rule the fake breaks on purpose, so a test can show the conformance kit
/// catches it (§AR-testing.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Defect {
    /// An attempt that ends `unknown` submits once more, as a library retry
    /// would.
    Resubmits,
    /// A fault is classified the other way: `rejected` as `unknown`, and
    /// `unknown` as `rejected`.
    Misclassifies,
    /// The keeper acknowledges a message before it is committed.
    AcksBeforeCommit,
    /// Reception marks what it read, as a read receipt or `\Seen` would.
    MarksRead,
    /// A probe on another connection is committed as lease evidence.
    LeaseFromProbe,
    /// Every session numbers its connection 1.
    ReusesConnection,
    /// An edit's words carry an `[edited]` marker.
    MarksEdits,
    /// Every message's time is rounded down to the second.
    RoundsTimes,
    /// Native mentions are dropped.
    DropsMentions,
    /// Every venue is reported with no room.
    HidesRooms,
    /// A settle sets `\Seen` on what it moves.
    SettleFlags,
}
