//! The lease check: a keeper's lease is granted only from its receiving
//! session (§FS-record.3.2, §AR-networks.3, §AR-testing.3).
//!
//! The kit feeds each session's events to the same [`Lease`] the actor keeps.
//! A session's receiving connection is the one it caught up on, named by its
//! `Frontier`. A healthy session must earn the lease from that connection
//! alone; a session whose receiving connection never answers, while a probe or
//! a local endpoint does, must commit no evidence at all; and the next session
//! must number a connection of its own, so nothing the first earned carries
//! over.

use std::time::Duration;

use super::Verdict;
use super::peer::{Scene, ScriptedPeer};
use super::session::{self, Commits, Played};
use crate::lease::{Lease, LeaseStatus, MaxLeaseAge, MonoTime};
use crate::sink::KeeperEvent;
use akoe_model::network::Shape;

/// The verdict of [`Check::LeaseFromSession`](super::Check::LeaseFromSession).
pub(super) async fn check<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Verdict {
    let mut set = peer.adapter();
    let Some(facts) = set.facts() else {
        return Verdict::Failed("the adapter offers no capability".into());
    };
    if facts.shape == Shape::Reader {
        return if set.keeper.is_some() {
            Verdict::Failed("a reader network's adapter has a keeper".into())
        } else {
            Verdict::Skipped("a reader holds no lease; its read vouches (§AR-networks.1)".into())
        };
    }
    let Some(mut keeper) = set.keeper.take() else {
        return Verdict::Failed("a keeper network's adapter has no keeper".into());
    };
    let mut problems = Vec::new();

    if !peer.script_session(Scene::Healthy) {
        return Verdict::Failed("the peer cannot play a healthy session".into());
    }
    let healthy = session::play(keeper.as_mut(), peer, Commits::All).await;
    judge("the healthy session", &healthy, &mut problems);
    if healthy.evidence().is_empty() {
        problems.push("the healthy session committed no lease evidence".into());
    } else if !matches!(lease_after(&healthy), LeaseStatus::Held(_)) {
        problems.push("the healthy session did not earn the lease".into());
    }

    if !peer.script_session(Scene::Silent) {
        return Verdict::Failed("the peer cannot play a silent session".into());
    }
    let silent = session::play(keeper.as_mut(), peer, Commits::All).await;
    judge("the silent session", &silent, &mut problems);
    if !silent.evidence().is_empty() {
        problems.push("a probe or local endpoint was committed as lease evidence".into());
    }
    if matches!(lease_after(&silent), LeaseStatus::Held(_)) {
        problems.push("the silent session held the lease".into());
    }
    let reused = silent
        .receiving()
        .iter()
        .any(|c| healthy.receiving().contains(c));
    if reused {
        problems.push("the second session reused the first session's connection".into());
    }
    Verdict::from_problems(problems)
}

/// What every session must show: it ended, caught up on one connection, and
/// named no other connection in its evidence.
fn judge(what: &str, played: &Played, problems: &mut Vec<String>) {
    if played.end.is_none() {
        problems.push(format!("{what} did not end in time"));
    }
    match played.receiving().as_slice() {
        [] => problems.push(format!("{what} committed no catch-up frontier")),
        [receiving] => {
            if played.evidence().iter().any(|c| c != receiving) {
                problems.push(format!("{what} named another connection's evidence"));
            }
        }
        _ => problems.push(format!("{what} caught up on more than one connection")),
    }
}

/// The lease the actor would hold once the session's events are committed and
/// before its end is: connected on the receiving connection, then each event
/// in order, read at the newest evidence.
fn lease_after(played: &Played) -> LeaseStatus {
    let mut lease = Lease::new(MaxLeaseAge(Duration::MAX));
    if let Some(receiving) = played.receiving().first() {
        lease.connected(*receiving);
    }
    let mut newest = MonoTime(Duration::ZERO);
    for event in &played.events {
        match event {
            KeeperEvent::Frontier(f) => lease.frontier(*f),
            KeeperEvent::Lease { connection, at } => {
                lease.evidence(*connection, *at);
                newest = newest.max(*at);
            }
            KeeperEvent::Gap(_) => lease.gap(),
            _ => {}
        }
    }
    lease.status(newest)
}
