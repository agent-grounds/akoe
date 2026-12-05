//! The fake's deliberate defects in what it reports, so a test can show the
//! conformance kit catches each (§AR-testing.3).
//!
//! Each distorts a fact the way a careless adapter would: a marker in an
//! edit's words (§FS-record.6.2), a time rounded to the second, a native
//! mention dropped (§FS-names.1.6), a room left unspelled (§AR-networks.7).
//! With no defect scripted, every fact passes through unchanged.

use akoe_model::Timestamp;
use akoe_model::message::{ObservedMessage, Revision};
use akoe_net::observation::{Observation, RoomFact, VenueFact};
use akoe_net::sink::KeeperEvent;

use crate::script::{Defect, Script};

/// `event` as the fake's defects report it.
pub(crate) fn event(s: &Script, event: KeeperEvent) -> KeeperEvent {
    match event {
        KeeperEvent::Received { venue, message } => KeeperEvent::Received {
            venue: self::venue(s, venue),
            message: self::message(s, message),
        },
        KeeperEvent::OwnSent { venue, message } => KeeperEvent::OwnSent {
            venue: self::venue(s, venue),
            message: self::message(s, message),
        },
        KeeperEvent::Edited(r) => KeeperEvent::Edited(revision(s, r)),
        other => other,
    }
}

/// `read` as the fake's defects report it.
pub(crate) fn observation(s: &Script, mut read: Observation) -> Observation {
    for c in &mut read.conversations {
        c.venue = venue(s, c.venue.clone());
        for m in &mut c.messages {
            *m = message(s, m.clone());
        }
        for r in &mut c.revisions {
            *r = revision(s, r.clone());
        }
    }
    read
}

fn venue(s: &Script, mut venue: VenueFact) -> VenueFact {
    if s.has(Defect::HidesRooms) {
        venue.room = RoomFact::Direct;
    }
    venue
}

fn message(s: &Script, mut m: ObservedMessage) -> ObservedMessage {
    if s.has(Defect::RoundsTimes) {
        let nanos = m.sent_at.unix_nanos();
        m.sent_at = Timestamp::from_unix_nanos(nanos - nanos.rem_euclid(1_000_000_000))
            .unwrap_or(m.sent_at);
    }
    if s.has(Defect::DropsMentions) {
        m.addressing.mentions.clear();
    }
    m
}

fn revision(s: &Script, mut r: Revision) -> Revision {
    if s.has(Defect::MarksEdits) {
        r.words = r.words.map(|w| format!("[edited] {w}"));
    }
    r
}
