//! A scripted network implementing the adapter traits, for the ledger's and
//! the daemon's tests and for `akoed --features fake-network`
//! (§AR-testing.2, §AR-crates.1).
//!
//! A test pushes what the network will do — the next observations, attempt
//! outcomes and settle answers, or a keeper's events — and reads back every
//! submission the sender made, so "one attempt is one submission" is checked
//! by counting (§AR-testing.3). With nothing scripted, a read observes nothing
//! new, an attempt is accepted and a settle is done. A skeleton: scripted
//! faults, delays and the keeper's lease timing come with the builders.

mod cache;

pub use cache::MemoryCache;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;

use akoe_model::Timestamp;
use akoe_model::diagnosis::Refusal;
use akoe_model::network::Shape;
use akoe_model::payload::Identity;
use akoe_model::scope::Scope;
use akoe_net::cache::ReadCache;
use akoe_net::facts::NetworkFacts;
use akoe_net::observation::{Observation, ReadFailure};
use akoe_net::send::{Admitted, Attempt, FollowUp, Frozen, Transient};
use akoe_net::settle::{Settle, ThreadRef};
use akoe_net::sink::{EventSink, KeeperEvent, SessionEnd};
use akoe_net::{Adapter, AdapterSet, Keeper, Reader, Sender, Settler};

/// What the fake network will do next, and what it saw.
#[derive(Debug)]
pub struct Script {
    /// The facts every capability states.
    pub facts: NetworkFacts,
    /// The time an unscripted read completes at.
    pub now: Timestamp,
    /// The next reads' results, in order.
    pub observations: VecDeque<Result<Observation, ReadFailure>>,
    /// The next attempts' outcomes, in order.
    pub attempts: VecDeque<Attempt>,
    /// The next settles' answers, in order.
    pub settles: VecDeque<Settle>,
    /// The next follow-ups' results, in order.
    pub follow_ups: VecDeque<Result<(), Transient>>,
    /// The events the next keeper session commits, then ends.
    pub keeper_events: VecDeque<KeeperEvent>,
    /// Every submission an attempt made, in order.
    pub submissions: Vec<Frozen>,
    /// Every follow-up asked for, in order.
    pub followed_up: Vec<FollowUp>,
    /// Every thread settle was asked for, in order.
    pub settled: Vec<ThreadRef>,
    rendered: u64,
}

/// A scripted network: a handle on its script, and the capabilities over it.
#[derive(Debug, Clone)]
pub struct FakeNetwork {
    script: Arc<Mutex<Script>>,
}

impl FakeNetwork {
    /// A network with `facts`, whose unscripted reads complete at `now`.
    pub fn new(facts: NetworkFacts, now: Timestamp) -> Self {
        Self {
            script: Arc::new(Mutex::new(Script {
                facts,
                now,
                observations: VecDeque::new(),
                attempts: VecDeque::new(),
                settles: VecDeque::new(),
                follow_ups: VecDeque::new(),
                keeper_events: VecDeque::new(),
                submissions: Vec::new(),
                followed_up: Vec::new(),
                settled: Vec::new(),
                rendered: 0,
            })),
        }
    }

    /// A mail-like reader that can send and settle.
    pub fn mail(now: Timestamp) -> Self {
        Self::new(NetworkFacts::mail(true), now)
    }

    /// The script, to push what comes next or read what was seen.
    pub fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The submissions made so far.
    pub fn submissions(&self) -> Vec<Frozen> {
        self.script().submissions.clone()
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

/// One capability of a [`FakeNetwork`].
#[derive(Debug)]
struct FakePart {
    script: Arc<Mutex<Script>>,
}

impl FakePart {
    fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(|e| e.into_inner())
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
        _scope: &Scope,
        _cache: &mut dyn ReadCache,
    ) -> Result<Observation, ReadFailure> {
        let mut s = self.script();
        s.observations.pop_front().unwrap_or_else(|| {
            Ok(Observation {
                completed_at: s.now,
                conversations: Vec::new(),
                cursor: None,
            })
        })
    }
}

#[async_trait]
impl Keeper for FakePart {
    async fn run(&mut self, sink: EventSink) -> SessionEnd {
        loop {
            let next = self.script().keeper_events.pop_front();
            let Some(event) = next else {
                return SessionEnd::Disconnected("the script ended".to_owned());
            };
            if let Err(e) = sink.commit(event).await {
                return SessionEnd::CommitRefused(e);
            }
        }
    }
}

#[async_trait]
impl Sender for FakePart {
    fn render(&self, op: &Admitted) -> Result<Frozen, Refusal> {
        let mut s = self.script();
        s.rendered += 1;
        Ok(Frozen {
            bytes: Identity::of(&op.payload).as_bytes().to_vec(),
            native_id: format!("<fake.{}.{}@example.org>", op.number, s.rendered)
                .parse()
                .ok(),
        })
    }

    async fn attempt(&mut self, frozen: &Frozen) -> Attempt {
        let mut s = self.script();
        s.submissions.push(frozen.clone());
        s.attempts
            .pop_front()
            .unwrap_or(Attempt::Accepted { network_id: None })
    }

    async fn follow_up(&mut self, follow_up: &FollowUp) -> Result<(), Transient> {
        let mut s = self.script();
        s.followed_up.push(follow_up.clone());
        s.follow_ups.pop_front().unwrap_or(Ok(()))
    }
}

#[async_trait]
impl Settler for FakePart {
    async fn settle(&mut self, thread: &ThreadRef) -> Settle {
        let mut s = self.script();
        s.settled.push(thread.clone());
        s.settles.pop_front().unwrap_or(Settle::Settled)
    }
}

#[cfg(test)]
mod tests;
