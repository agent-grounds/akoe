//! The fake network as the conformance kit's scripted peer, so the kit runs
//! against `akoe-net-fake` like any adapter (§AR-testing.3).
//!
//! Its plays become the script's: acceptance is an answer carrying a network
//! id, a fault is a [`Play::Fault`] the fake classifies by where it fell, a
//! healthy session catches up, answers, delivers and closes. What reached the
//! network, what was acknowledged and what a contact could see are read from
//! the script's records.

use std::time::Duration;

use akoe_model::network::Shape;
use akoe_model::payload::{Payload, SendPayload};
use akoe_model::scope::{LabelSelection, MailScope, MailSelection, NetworkScope, ScopeVersion};
use akoe_model::{NativeId, Network, OperationKind, OperationNumber, PersonId, Scope, ScopeName};
use akoe_net::AdapterSet;
use akoe_net::cache::ReadCache;
use akoe_net::conformance::{Scene, ScriptedPeer, SendPlay};
use akoe_net::observation::VenueFact;
use akoe_net::send::{Admitted, Attempt, FollowUpKind};

use akoe_model::message::ObservedMessage;

use crate::script::{KeeperStep, Play};
use crate::{FakeNetwork, MemoryCache, fixture};

/// The owner's address on the fake account.
const OWNER: &str = "owner@example.org";

/// A [`FakeNetwork`] as a [`ScriptedPeer`].
#[derive(Debug)]
pub struct FakePeer {
    net: FakeNetwork,
    issued: Option<NativeId>,
    pending: Vec<(VenueFact, ObservedMessage)>,
    delivered: u64,
}

impl FakePeer {
    /// The peer over `net`.
    pub fn new(net: FakeNetwork) -> Self {
        Self {
            net,
            issued: None,
            pending: Vec::new(),
            delivered: 0,
        }
    }

    /// The network it scripts.
    pub fn network(&self) -> &FakeNetwork {
        &self.net
    }

    fn shape(&self) -> Shape {
        self.net.script().facts.shape
    }

    /// Two messages from Ana and Bo, new on every call.
    fn inbound(&mut self) -> Vec<ObservedMessage> {
        let now = self.net.script().now;
        ["ana@example.org", "bo@example.org"]
            .into_iter()
            .map(|author| {
                self.delivered += 1;
                let id = format!("<in.{}@example.org>", self.delivered);
                fixture::message(&id, author, now, "Is the order on its way?")
            })
            .collect()
    }
}

impl ScriptedPeer for FakePeer {
    fn adapter(&mut self) -> AdapterSet {
        self.net.adapter_set()
    }

    fn visible_acts(&self) -> Vec<String> {
        self.net.script().visible.clone()
    }

    fn quiet(&self) -> Duration {
        Duration::ZERO
    }

    fn deadline(&self) -> Duration {
        Duration::from_secs(5)
    }

    fn admitted(&self, number: OperationNumber) -> Option<Admitted> {
        let owner: PersonId = OWNER.parse().ok()?;
        Some(Admitted {
            number,
            kind: OperationKind::Send,
            payload: Payload::Send(SendPayload {
                to: vec!["ana@example.org".to_owned()],
                cc: Vec::new(),
                subject: Some(format!("Order {number}")),
                label: None,
                body: format!("Order {number} is confirmed."),
                reply_to: None,
            }),
            from: owner.clone(),
            owner: vec![owner],
            context: None,
        })
    }

    fn script_send(&mut self, play: SendPlay) -> bool {
        let play = match play {
            SendPlay::Accept => {
                let n = self.net.script().reached.len() + 1;
                let id: Option<NativeId> = format!("<net.{n}@example.org>").parse().ok();
                self.issued = id.clone();
                Play::Answer(Attempt::Accepted { network_id: id })
            }
            SendPlay::Fail(point) => Play::Fault(point),
        };
        self.net.script().plays.push_back(play);
        true
    }

    fn submissions(&self) -> usize {
        self.net.script().reached.len()
    }

    fn acknowledged_send(&self) -> Option<NativeId> {
        self.issued.clone()
    }

    fn follow_ups(&self) -> Vec<FollowUpKind> {
        if self.net.script().facts.network == Network::Mail {
            vec![FollowUpKind::SentFiling {
                folder: "Sent".to_owned(),
            }]
        } else {
            Vec::new()
        }
    }

    fn scope(&self) -> Option<Scope> {
        (self.shape() == Shape::Reader).then(|| Scope {
            name: ScopeName::all(),
            version: ScopeVersion(1),
            start_date: None,
            owner: OWNER.parse().ok().into_iter().collect(),
            network: NetworkScope::Mail(MailScope {
                folders: vec!["INBOX".to_owned()],
                sent: Some("Sent".to_owned()),
                archive: Some("Archive".to_owned()),
                selection: MailSelection::AllDelivered,
                excluded_senders: Vec::new(),
                labels: LabelSelection::Any,
            }),
        })
    }

    fn cache(&mut self) -> Option<Box<dyn ReadCache>> {
        Some(Box::new(MemoryCache::default()))
    }

    fn deliver(&mut self) -> Vec<NativeId> {
        let messages = self.inbound();
        let ids: Vec<NativeId> = messages.iter().map(|m| m.native_id.clone()).collect();
        if self.shape() == Shape::Reader {
            let refs: Vec<&NativeId> = ids.iter().collect();
            let found = fixture::conversation(fixture::mail_thread(&refs), messages);
            self.net.script().mailbox.push(found);
        } else {
            let venue = fixture::direct("15550142@s.whatsapp.net");
            self.pending
                .extend(messages.into_iter().map(|m| (venue.clone(), m)));
        }
        ids
    }

    fn script_session(&mut self, scene: Scene) -> bool {
        let mut steps = vec![KeeperStep::CatchUp];
        match scene {
            Scene::Healthy => {
                steps.push(KeeperStep::Answer);
                steps.extend(
                    self.pending
                        .drain(..)
                        .map(|(venue, message)| KeeperStep::Deliver { venue, message }),
                );
                steps.push(KeeperStep::Advance(Duration::from_secs(60)));
                steps.push(KeeperStep::Answer);
            }
            Scene::Silent => {
                steps.push(KeeperStep::Probe);
                steps.push(KeeperStep::Advance(Duration::from_secs(60)));
                steps.push(KeeperStep::Probe);
            }
        }
        steps.push(KeeperStep::Disconnect(
            "the peer closed the connection".to_owned(),
        ));
        // What a session that ended early left unplayed is not the next session's.
        let mut s = self.net.script();
        s.keeper_steps.clear();
        s.keeper_steps.extend(steps);
        true
    }

    fn delivery_acks(&self) -> Vec<NativeId> {
        self.net.script().acked.clone()
    }
}
