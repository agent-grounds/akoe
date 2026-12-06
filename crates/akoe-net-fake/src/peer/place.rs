//! How the fake peer places facts for the next reception: into the standing
//! mailbox for a reader, or as steps of the next session for a keeper
//! (§AR-networks.2, §AR-testing.3).
//!
//! A reader's edit adds a revision and new words to the conversation holding
//! the message; a deletion takes the message out and leaves a tombstone, as a
//! re-read of the edit window would find (§AR-networks.5). A keeper's become
//! `Edited` and `Deleted` events of the next session.

use akoe_model::message::{ObservedMessage, Revision, Tombstone};
use akoe_model::network::Shape;
use akoe_model::{NativeId, PersonId, Room};
use akoe_net::observation::{RoomFact, Venue, VenueFact};
use akoe_net::sink::KeeperEvent;

use super::FakePeer;
use crate::fixture;
use crate::script::KeeperStep;

/// A synthetic group of the fake chat network (§FS-privacy.3).
pub(super) const GROUP: &str = "15550100-1733390000@g.us";

impl FakePeer {
    pub(super) fn shape(&self) -> Shape {
        self.net.script().facts.shape
    }

    /// A fresh native id, unlike every other this peer made.
    pub(super) fn fresh(&mut self, kind: &str) -> String {
        self.made += 1;
        format!("<{kind}.{}@example.org>", self.made)
    }

    /// The owner's identity on this account.
    pub(super) fn owner_id(&self) -> PersonId {
        let id = match self.shape() {
            Shape::Reader => "owner@example.org",
            Shape::Keeper => "15550100@s.whatsapp.net",
        };
        fixture_id(id)
    }

    /// The venue a placed message goes to: a mail thread or the direct chat.
    pub(super) fn default_venue(&self, id: &NativeId) -> VenueFact {
        match self.shape() {
            Shape::Reader => fixture::mail_thread(&[id]),
            Shape::Keeper => fixture::direct("15550142@s.whatsapp.net"),
        }
    }

    /// The group, in its room (§AR-networks.7).
    pub(super) fn group() -> VenueFact {
        VenueFact {
            venue: Venue::Stream {
                id: fixture_id(GROUP),
            },
            room: RoomFact::In(Room::WhatsApp {
                group: GROUP.to_owned(),
            }),
            aliases: Vec::new(),
            name: None,
            link: None,
        }
    }

    /// Places `message` in `venue` for the next reception.
    pub(super) fn place(&mut self, venue: VenueFact, message: ObservedMessage) {
        if self.shape() == Shape::Keeper {
            self.pending.push(KeeperStep::Deliver { venue, message });
            return;
        }
        let mut s = self.net.script();
        match s.mailbox.iter_mut().find(|c| c.venue == venue) {
            Some(c) => c.messages.push(message),
            None => s.mailbox.push(fixture::conversation(venue, vec![message])),
        }
    }

    /// Adds `message` to the mail thread holding `of`, as a reply.
    pub(super) fn place_in_thread(&mut self, of: &NativeId, message: ObservedMessage) -> bool {
        let mut s = self.net.script();
        let Some(c) = s
            .mailbox
            .iter_mut()
            .find(|c| c.messages.iter().any(|m| &m.native_id == of))
        else {
            return false;
        };
        c.venue.aliases.push(message.native_id.clone());
        c.messages.push(message);
        true
    }

    /// Places an edit of `id` with new `words`.
    pub(super) fn revise(&mut self, id: &NativeId, words: &str) {
        let revision = Revision {
            message: id.clone(),
            words: Some(words.to_owned()),
            at: self.net.script().now,
        };
        if self.shape() == Shape::Keeper {
            self.pending
                .push(KeeperStep::Event(KeeperEvent::Edited(revision)));
            return;
        }
        let mut s = self.net.script();
        for c in s.mailbox.iter_mut() {
            if let Some(m) = c.messages.iter_mut().find(|m| &m.native_id == id) {
                m.words = Some(words.to_owned());
                c.revisions.push(revision.clone());
            }
        }
    }

    /// Places a deletion of `id`, with no deletion text of the network's.
    pub(super) fn tombstone(&mut self, id: &NativeId) {
        let tombstone = Tombstone {
            message: id.clone(),
            at: self.net.script().now,
            deletion_text: None,
        };
        if self.shape() == Shape::Keeper {
            self.pending
                .push(KeeperStep::Event(KeeperEvent::Deleted(tombstone)));
            return;
        }
        let mut s = self.net.script();
        for c in s.mailbox.iter_mut() {
            if c.messages.iter().any(|m| &m.native_id == id) {
                c.messages.retain(|m| &m.native_id != id);
                c.tombstones.push(tombstone.clone());
            }
        }
    }

    /// A healthy session's steps: catch up, answer, deliver `pending`, answer,
    /// close.
    pub(super) fn healthy(pending: Vec<KeeperStep>) -> Vec<KeeperStep> {
        let mut steps = vec![KeeperStep::CatchUp, KeeperStep::Answer];
        steps.extend(pending);
        steps.push(KeeperStep::Advance(std::time::Duration::from_secs(60)));
        steps.push(KeeperStep::Answer);
        steps.push(KeeperStep::Disconnect(
            "the peer closed the connection".to_owned(),
        ));
        steps
    }
}

/// An id of the fixture's own, which always parses.
pub(super) fn fixture_id<T: std::str::FromStr>(s: &str) -> T {
    s.parse()
        .unwrap_or_else(|_| panic!("fixture id {s:?} does not parse"))
}
