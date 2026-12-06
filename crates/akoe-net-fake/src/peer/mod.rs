//! The fake network as the conformance kit's scripted peer, so the kit runs
//! against `akoe-net-fake` like any adapter (§AR-testing.3).
//!
//! Its plays become the script's: acceptance is an answer carrying a network
//! id, a fault is a [`Play::Fault`] the fake classifies by where it fell, a
//! healthy session catches up, answers, delivers what was placed and closes.
//! What reached the network, what was acknowledged and what a contact could
//! see are read from the script's records.

mod place;

use std::time::Duration;

use akoe_model::diagnosis::SettleRefusal;
use akoe_model::message::ObservedMessage;
use akoe_model::network::Shape;
use akoe_model::payload::{Payload, SendPayload};
use akoe_model::scope::{LabelSelection, MailScope, MailSelection, NetworkScope, ScopeVersion};
use akoe_model::{
    ConversationKey, NativeId, Network, OperationKind, OperationNumber, PersonId, Scope, ScopeName,
    Timestamp,
};
use akoe_net::AdapterSet;
use akoe_net::cache::ReadCache;
use akoe_net::conformance::{Scene, ScriptedPeer, SendPlay};
use akoe_net::observation::RoomFact;
use akoe_net::send::{Admitted, Attempt, FollowUpKind};
use akoe_net::settle::{Settle, ThreadRef};

use crate::script::{KeeperStep, Play};
use crate::{FakeNetwork, MemoryCache, fixture};
use place::fixture_id;

/// A [`FakeNetwork`] as a [`ScriptedPeer`].
#[derive(Debug)]
pub struct FakePeer {
    net: FakeNetwork,
    issued: Option<NativeId>,
    pending: Vec<KeeperStep>,
    second: Option<FakeNetwork>,
    made: u64,
}

impl FakePeer {
    /// The peer over `net`.
    pub fn new(net: FakeNetwork) -> Self {
        Self {
            net,
            issued: None,
            pending: Vec::new(),
            second: None,
            made: 0,
        }
    }

    /// The network it scripts.
    pub fn network(&self) -> &FakeNetwork {
        &self.net
    }

    fn message(&mut self, author: &str, at: Timestamp, words: &str) -> ObservedMessage {
        let id = self.fresh("in");
        fixture::message(&id, author, at, words)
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
        let owner = self.owner_id();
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
                let id: NativeId = fixture_id(&self.fresh("net"));
                self.issued = Some(id.clone());
                Play::Answer(Attempt::Accepted {
                    network_id: Some(id),
                })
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
        if self.net.script().facts.network != Network::Mail {
            return Vec::new();
        }
        vec![FollowUpKind::SentFiling {
            folder: "Sent".to_owned(),
        }]
    }

    fn scope(&self) -> Option<Scope> {
        (self.shape() == Shape::Reader).then(|| Scope {
            name: ScopeName::all(),
            version: ScopeVersion(1),
            start_date: None,
            owner: vec![self.owner_id()],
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
        let now = self.net.script().now;
        let mut ids = Vec::new();
        for author in ["ana@example.org", "bo@example.org"] {
            let m = self.message(author, now, "Is the order on its way?");
            ids.push(m.native_id.clone());
            self.place(self.default_venue(&m.native_id), m);
        }
        ids
    }

    fn script_session(&mut self, scene: Scene) -> bool {
        let steps = match scene {
            Scene::Healthy => Self::healthy(std::mem::take(&mut self.pending)),
            Scene::Silent => vec![
                KeeperStep::CatchUp,
                KeeperStep::Probe,
                KeeperStep::Advance(Duration::from_secs(60)),
                KeeperStep::Probe,
                KeeperStep::Disconnect("the peer closed the connection".to_owned()),
            ],
        };
        // What a session that ended early left unplayed is not the next session's.
        let mut s = self.net.script();
        s.keeper_steps.clear();
        s.keeper_steps.extend(steps);
        true
    }

    fn delivery_acks(&self) -> Vec<NativeId> {
        self.net.script().acked.clone()
    }

    fn owner(&self) -> Vec<PersonId> {
        vec![self.owner_id()]
    }

    fn deliver_precise(&mut self) -> Option<(NativeId, Timestamp)> {
        let (now, step) = {
            let s = self.net.script();
            (s.now, s.facts.precision.step())
        };
        let at = now.plus(step * 7);
        let m = self.message("ana@example.org", at, "The total is €100.");
        let id = m.native_id.clone();
        self.place(self.default_venue(&id), m);
        Some((id, at))
    }

    fn edit(&mut self, message: &NativeId) -> Option<String> {
        let words = "The total is €1,000.";
        self.revise(message, words);
        Some(words.to_owned())
    }

    fn delete(&mut self, message: &NativeId) -> bool {
        self.tombstone(message);
        true
    }

    fn deliver_mention_of_other(&mut self) -> Option<(NativeId, PersonId)> {
        if self.shape() == Shape::Reader {
            return None;
        }
        let now = self.net.script().now;
        let cy: PersonId = fixture_id("15550152@s.whatsapp.net");
        let mut m = self.message("15550151@s.whatsapp.net", now, "@Cy, are you coming?");
        m.addressing.mentions.push(cy.clone());
        let id = m.native_id.clone();
        self.place(Self::group(), m);
        Some((id, cy))
    }

    fn place_rooms(&mut self) -> Vec<(NativeId, RoomFact)> {
        let now = self.net.script().now;
        let author = match self.shape() {
            Shape::Reader => "ana@example.org",
            Shape::Keeper => "15550142@s.whatsapp.net",
        };
        let direct = self.message(author, now, "Lunch on Friday?");
        let direct_id = direct.native_id.clone();
        self.place(self.default_venue(&direct_id), direct.clone());
        let mut cases = vec![(direct_id, self.default_venue(&direct.native_id).room)];
        if self.shape() == Shape::Keeper {
            let in_group = self.message("15550151@s.whatsapp.net", now, "Projector tonight?");
            cases.push((in_group.native_id.clone(), Self::group().room));
            self.place(Self::group(), in_group.clone());
            let facts = self.net.script().facts.clone();
            let second = FakeNetwork::new(facts, now);
            second.script().keeper_steps.extend(Self::healthy(vec![
                KeeperStep::Deliver {
                    venue: self.default_venue(&direct.native_id),
                    message: direct,
                },
                KeeperStep::Deliver {
                    venue: Self::group(),
                    message: in_group,
                },
            ]));
            self.second = Some(second);
        }
        cases
    }

    fn second_account(&mut self) -> Option<AdapterSet> {
        self.second.as_ref().map(FakeNetwork::adapter_set)
    }

    fn place_thread(&mut self) -> Option<ThreadRef> {
        if self.shape() == Shape::Keeper {
            return None;
        }
        let now = self.net.script().now;
        let first = self.message("ana@example.org", now, "Two crates are ready.");
        let first_id = first.native_id.clone();
        self.place(self.default_venue(&first_id), first);
        let answer = self.message("owner@example.org", now, "Thanks, confirmed.");
        let answer_id = answer.native_id.clone();
        self.place_in_thread(&first_id, answer);
        Some(ThreadRef {
            conversation: ConversationKey(12),
            message_ids: vec![first_id, answer_id],
            indexed: Vec::new(),
            archive: Some("Archive".into()),
        })
    }

    fn reply_to(&mut self, thread: &ThreadRef) -> Option<NativeId> {
        let now = self.net.script().now;
        let reply = self.message("ana@example.org", now, "They ship on Monday.");
        let id = reply.native_id.clone();
        self.place_in_thread(thread.message_ids.first()?, reply)
            .then_some(id)
    }

    fn adapter_without_archive(&mut self) -> Option<AdapterSet> {
        let (facts, now) = {
            let s = self.net.script();
            (s.facts.clone(), s.now)
        };
        let bare = FakeNetwork::new(facts, now);
        bare.script()
            .settles
            .push_back(Settle::Refused(SettleRefusal::NoArchiveFolder));
        Some(bare.adapter_set())
    }
}
