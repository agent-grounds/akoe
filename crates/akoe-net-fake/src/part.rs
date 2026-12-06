//! One capability of the fake network: the reader, the sender and the settler
//! over the shared script (§AR-networks.2, §AR-testing.2).
//!
//! The sender records every attempt as a submission before it plays it, so a
//! test counts attempts; it records what reached the network apart, and
//! classifies a scripted fault by where it fell, as a real adapter must
//! (§AR-networks.2): `rejected` before any byte of the message could reach the
//! network or on a definite refusal, `unknown` after that without an
//! acknowledgement. On mail it reads a standing message's headers and words
//! from the mailbox, as a fetch on a connection of its own would
//! (§AR-networks.4).

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;

use akoe_model::diagnosis::Refusal;
use akoe_model::mail::MailHeaders;
use akoe_model::payload::{Identity, Payload};
use akoe_model::{NativeId, Network, Outcome, Scope};
use akoe_net::cache::ReadCache;
use akoe_net::conformance::SendFault;
use akoe_net::facts::NetworkFacts;
use akoe_net::observation::{Observation, ReadFailure};
use akoe_net::send::{Admitted, Attempt, FollowUp, Frozen, Transient};
use akoe_net::settle::{Settle, ThreadRef};
use akoe_net::{Adapter, Reader, Sender, Settler};

use crate::control::Record;
use crate::defects;
use crate::hold::Hold;
use crate::script::{Defect, Play, Script};

/// One capability of a [`FakeNetwork`](crate::FakeNetwork).
#[derive(Debug)]
pub(crate) struct FakePart {
    pub(crate) script: Arc<Mutex<Script>>,
}

impl FakePart {
    pub(crate) fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The script, with the commands a test appended since applied.
    pub(crate) fn synced(&self) -> MutexGuard<'_, Script> {
        let mut s = self.script();
        s.sync();
        s
    }
}

impl Adapter for FakePart {
    fn facts(&self) -> NetworkFacts {
        self.script().facts.clone()
    }
}

#[async_trait]
impl Reader for FakePart {
    async fn observe(
        &mut self,
        scope: &Scope,
        _cache: &mut dyn ReadCache,
    ) -> Result<Observation, ReadFailure> {
        let hold = {
            let mut s = self.synced();
            s.observed.push(scope.clone());
            s.record(Record::Read);
            s.read_holds.pop_front()
        };
        if let Some(hold) = hold {
            self.wait(hold).await;
        }
        let mut s = self.synced();
        let read = s
            .observations
            .pop_front()
            .unwrap_or_else(|| {
                Ok(Observation {
                    completed_at: s.time(),
                    conversations: s.mailbox.clone(),
                    cursor: None,
                })
            })
            .map(|o| defects::observation(&s, o));
        if s.has(Defect::MarksRead)
            && let Ok(o) = &read
        {
            for _ in o.conversations.iter().flat_map(|c| &c.messages) {
                s.show("STORE +FLAGS (\\Seen)");
            }
        }
        read
    }
}

/// What a fault at `point` is classified as, and why, in words that carry no
/// content (§AR-networks.2).
fn classify(point: SendFault) -> Attempt {
    let why = match point {
        SendFault::Unreachable => "the connection was refused",
        SendFault::Handshake => "the handshake failed",
        SendFault::Destination => "the destination was refused",
        SendFault::Content => "the network refused the message",
        SendFault::Transfer => "the connection broke during the transfer",
        SendFault::Reset => "the connection reset before the answer",
        SendFault::Silence => "no answer before the timeout",
    }
    .to_owned();
    match point.outcome() {
        Outcome::Rejected => Attempt::Rejected { why },
        _ => Attempt::Unknown { why },
    }
}

/// The other classification, for [`Defect::Misclassifies`].
fn swapped(attempt: Attempt) -> Attempt {
    match attempt {
        Attempt::Rejected { why } => Attempt::Unknown { why },
        Attempt::Unknown { why } => Attempt::Rejected { why },
        accepted => accepted,
    }
}

impl FakePart {
    /// Waits at `hold`, applying a followed directory's commands meanwhile,
    /// since a release may be what lets it go on.
    async fn wait<T>(&self, hold: Hold<T>) -> Option<T> {
        let mut wait = Box::pin(hold.wait());
        loop {
            match tokio::time::timeout(HANG_POLL, &mut wait).await {
                Ok(answer) => return answer,
                Err(_) => drop(self.synced()),
            }
        }
    }

    /// Waits out a hung attempt.
    async fn hang(&self, hold: Hold<Attempt>) -> Attempt {
        self.wait(hold).await.unwrap_or(Attempt::Unknown {
            why: "no answer came".to_owned(),
        })
    }
}

/// How often a held call looks for its release in a followed directory.
const HANG_POLL: Duration = Duration::from_millis(5);

#[async_trait]
impl Sender for FakePart {
    fn render(&self, op: &Admitted) -> Result<Frozen, Refusal> {
        if let Payload::Send(p) = &op.payload
            && p.label.as_deref() == Some("")
        {
            // As the mail adapter: an empty label names no room (§AR-networks.4.1).
            return Err(Refusal::Unrenderable("the label is empty".to_owned()));
        }
        let mut s = self.synced();
        if let Some(refusal) = s.render_refusals.pop_front() {
            return Err(refusal);
        }
        s.rendered += 1;
        Ok(Frozen {
            bytes: Identity::of(&op.payload).as_bytes().to_vec(),
            native_id: format!("<fake.{}.{}@example.org>", op.number, s.rendered)
                .parse()
                .ok(),
        })
    }

    async fn attempt(&mut self, frozen: &Frozen) -> Attempt {
        let (play, reached) = {
            let mut s = self.synced();
            let play = match s.plays.pop_front() {
                Some(play) => play,
                None => Play::Answer(
                    s.attempts
                        .pop_front()
                        .unwrap_or(Attempt::Accepted { network_id: None }),
                ),
            };
            let reached = match &play {
                Play::Fault(point) => point.submits(),
                Play::Answer(_) | Play::Hang(_) => true,
            };
            s.submitted(frozen, reached);
            (play, reached)
        };
        let attempt = match play {
            Play::Answer(attempt) => attempt,
            Play::Fault(point) if self.script().has(Defect::Misclassifies) => {
                swapped(classify(point))
            }
            Play::Fault(point) => classify(point),
            Play::Hang(hold) => self.hang(hold).await,
        };
        let mut s = self.script();
        if reached && attempt.outcome() == Outcome::Unknown && s.has(Defect::Resubmits) {
            s.submitted(frozen, true);
        }
        attempt
    }

    async fn follow_up(&mut self, follow_up: &FollowUp) -> Result<(), Transient> {
        let hold = {
            let mut s = self.synced();
            s.record(Record::FollowUp {
                operation: follow_up.operation,
            });
            s.followed_up.push(follow_up.clone());
            s.follow_up_holds.pop_front()
        };
        if let Some(hold) = hold {
            self.wait(hold).await;
        }
        self.synced().follow_ups.pop_front().unwrap_or(Ok(()))
    }

    fn share(&self) -> Option<Box<dyn Sender>> {
        Some(Box::new(FakePart {
            script: Arc::clone(&self.script),
        }))
    }

    async fn headers_of(&mut self, id: &NativeId) -> Result<Option<MailHeaders>, ReadFailure> {
        let unread = || ReadFailure::incomplete("a read of mail headers");
        let hold = {
            let mut s = self.synced();
            if s.facts.network != Network::Mail {
                return Err(unread());
            }
            s.record(Record::Headers);
            s.header_holds.pop_front()
        };
        if let Some(hold) = hold
            && self.wait(hold).await != Some(true)
        {
            return Err(unread());
        }
        Ok(crate::headers::of(&self.synced().mailbox, id))
    }

    async fn words_of(&mut self, id: &NativeId) -> Option<String> {
        crate::headers::words_of(&self.synced().mailbox, id)
    }
}

#[async_trait]
impl Settler for FakePart {
    async fn settle(&mut self, thread: &ThreadRef) -> Settle {
        let mut s = self.synced();
        s.record(Record::Settle {
            conversation: thread.conversation,
        });
        s.settled.push(thread.clone());
        if s.has(Defect::SettleFlags) {
            s.show("STORE +FLAGS (\\Seen)");
        }
        s.settles.pop_front().unwrap_or(Settle::Settled)
    }
}
