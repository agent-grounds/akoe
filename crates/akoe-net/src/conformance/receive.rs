//! One reception through whichever shape the adapter has, gathered into the
//! facts the actor would record: a read for a reader, a healthy session for a
//! keeper (§AR-networks.1, §AR-networks.2).
//!
//! A reader keeps one cache across a check's reads, as the account's store
//! would, so a reader that finds edits by comparing with its cache can. A
//! keeper's messages are grouped by their venue, a reader's by the
//! conversation the read reported.

use akoe_model::message::{ObservedMessage, Revision, Tombstone};
use akoe_model::network::Shape;
use akoe_model::{NativeId, Scope};
use tokio::time::timeout;

use super::peer::{Scene, ScriptedPeer};
use super::session::{self, Commits};
use crate::adapter::AdapterSet;
use crate::cache::ReadCache;
use crate::facts::NetworkFacts;
use crate::observation::VenueFact;
use crate::sink::KeeperEvent;

/// What one reception found.
#[derive(Debug, Default)]
pub(super) struct Found {
    /// Each conversation's venue and messages.
    pub groups: Vec<(VenueFact, Vec<ObservedMessage>)>,
    /// The edits found.
    pub revisions: Vec<Revision>,
    /// The deletions found.
    pub tombstones: Vec<Tombstone>,
}

impl Found {
    /// The conversation holding `id`.
    pub fn group_of(&self, id: &NativeId) -> Option<usize> {
        self.groups
            .iter()
            .position(|(_, ms)| ms.iter().any(|m| &m.native_id == id))
    }

    /// Every message reported under `id`.
    pub fn messages(&self, id: &NativeId) -> impl Iterator<Item = &ObservedMessage> {
        self.groups
            .iter()
            .flat_map(|(_, ms)| ms.iter())
            .filter(move |m| &m.native_id == id)
    }

    fn add(&mut self, venue: VenueFact, message: ObservedMessage) {
        match self.groups.iter_mut().find(|(v, _)| *v == venue) {
            Some((_, ms)) => ms.push(message),
            None => self.groups.push((venue, vec![message])),
        }
    }
}

/// An adapter set held for a check, with what its receptions need.
pub(super) struct Receiver {
    /// The capabilities; a check may take the settler or sender out.
    pub set: AdapterSet,
    /// The facts the set states.
    pub facts: NetworkFacts,
    scope: Option<Scope>,
    cache: Option<Box<dyn ReadCache>>,
    scripts: bool,
}

impl Receiver {
    /// The peer's adapter, which the kit scripts a session for before each
    /// keeper reception.
    pub fn new<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Result<Self, String> {
        let set = peer.adapter();
        Self::over(peer, set, true)
    }

    /// `set`, whose sessions the peer already scripted when `scripts` is
    /// false.
    pub fn over<P: ScriptedPeer + ?Sized>(
        peer: &mut P,
        set: AdapterSet,
        scripts: bool,
    ) -> Result<Self, String> {
        let facts = set.facts().ok_or("the adapter offers no capability")?;
        let (scope, cache) = match facts.shape {
            Shape::Reader => (peer.scope(), peer.cache()),
            Shape::Keeper => (None, None),
        };
        Ok(Self {
            set,
            facts,
            scope,
            cache,
            scripts,
        })
    }

    /// One reception, complete, or why it failed.
    pub async fn receive<P: ScriptedPeer + ?Sized>(
        &mut self,
        peer: &mut P,
    ) -> Result<Found, String> {
        let mut found = Found::default();
        match self.facts.shape {
            Shape::Reader => {
                let reader = self
                    .set
                    .reader
                    .as_mut()
                    .ok_or("a reader network has no reader")?;
                let (Some(scope), Some(cache)) = (&self.scope, self.cache.as_mut()) else {
                    return Err("the peer gives no scope or cache to read with".into());
                };
                let read = timeout(peer.deadline(), reader.observe(scope, cache.as_mut()))
                    .await
                    .map_err(|_| "a read did not end in time".to_owned())?
                    .map_err(|failed| format!("a read failed: {failed}"))?;
                for c in read.conversations {
                    found.groups.push((c.venue, c.messages));
                    found.revisions.extend(c.revisions);
                    found.tombstones.extend(c.tombstones);
                }
            }
            Shape::Keeper => {
                let keeper = self
                    .set
                    .keeper
                    .as_mut()
                    .ok_or("a keeper network has no keeper")?;
                if self.scripts && !peer.script_session(Scene::Healthy) {
                    return Err("the peer cannot play a healthy session".into());
                }
                let played = session::play(keeper.as_mut(), peer, Commits::All).await;
                if played.end.is_none() {
                    return Err("a session did not end in time".into());
                }
                for event in played.events {
                    match event {
                        KeeperEvent::Received { venue, message }
                        | KeeperEvent::OwnSent { venue, message } => found.add(venue, message),
                        KeeperEvent::Edited(r) => found.revisions.push(r),
                        KeeperEvent::Deleted(t) => found.tombstones.push(t),
                        _ => {}
                    }
                }
            }
        }
        Ok(found)
    }
}
