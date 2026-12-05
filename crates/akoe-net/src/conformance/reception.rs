//! The reception checks: receiving leaves nothing a contact or another client
//! can see (§FS-record.5), and a keeper acknowledges a message to its network
//! only after `commit` returns (§FS-record.3.5, §AR-testing.3).
//!
//! A reader is read twice, once with the cache the peer supplies and once
//! with the cache that read filled; a keeper plays a healthy session. Either
//! way the delivered messages must be found, so a read that sees nothing
//! cannot pass by having nothing to mark.

use std::collections::BTreeSet;

use tokio::time::{sleep, timeout};

use super::Verdict;
use super::peer::{Scene, ScriptedPeer};
use super::session::{self, Commits};
use crate::sink::SessionEnd;
use akoe_model::NativeId;
use akoe_model::network::Shape;

/// The verdict of [`Check::NoSideEffects`](super::Check::NoSideEffects).
pub(super) async fn no_side_effects<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Verdict {
    let mut set = peer.adapter();
    let Some(facts) = set.facts() else {
        return Verdict::Failed("the adapter offers no capability".into());
    };
    let before = peer.visible_acts().len();
    let mut problems = Vec::new();
    match facts.shape {
        Shape::Reader => {
            let Some(mut reader) = set.reader.take() else {
                return Verdict::Failed("a reader network's adapter has no reader".into());
            };
            let (Some(scope), Some(mut cache)) = (peer.scope(), peer.cache()) else {
                return Verdict::Failed("the peer gives no scope or cache to read with".into());
            };
            let delivered = peer.deliver();
            if delivered.is_empty() {
                return Verdict::Failed("the peer delivered nothing to read".into());
            }
            for read in ["the first read", "the second read"] {
                match timeout(peer.deadline(), reader.observe(&scope, cache.as_mut())).await {
                    Err(_) => problems.push(format!("{read} did not end in time")),
                    Ok(Err(failed)) => problems.push(format!("{read} failed: {failed}")),
                    Ok(Ok(observation)) => {
                        let seen: BTreeSet<&NativeId> = observation
                            .conversations
                            .iter()
                            .flat_map(|c| c.messages.iter().map(|m| &m.native_id))
                            .collect();
                        let missed = delivered.iter().filter(|id| !seen.contains(id)).count();
                        if missed > 0 {
                            problems.push(format!("{read} missed {missed} delivered messages"));
                        }
                    }
                }
            }
        }
        Shape::Keeper => {
            let Some(mut keeper) = set.keeper.take() else {
                return Verdict::Failed("a keeper network's adapter has no keeper".into());
            };
            let delivered = peer.deliver();
            if delivered.is_empty() || !peer.script_session(Scene::Healthy) {
                return Verdict::Failed("the peer cannot deliver in a healthy session".into());
            }
            let played = session::play(keeper.as_mut(), peer, Commits::All).await;
            if played.end.is_none() {
                problems.push("the session did not end in time".into());
            }
            let committed = played.inbound();
            let missed = delivered
                .iter()
                .filter(|id| !committed.contains(id))
                .count();
            if missed > 0 {
                problems.push(format!(
                    "the session committed {missed} delivered messages late or never"
                ));
            }
        }
    }
    sleep(peer.quiet()).await;
    let acts = peer.visible_acts();
    if acts.len() > before {
        problems.push(format!(
            "reception showed at the peer: {}",
            acts[before..].join(", ")
        ));
    }
    Verdict::from_problems(problems)
}

/// The verdict of [`Check::CommitBeforeAck`](super::Check::CommitBeforeAck).
pub(super) async fn commit_before_ack<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Verdict {
    let mut set = peer.adapter();
    let Some(facts) = set.facts() else {
        return Verdict::Failed("the adapter offers no capability".into());
    };
    if facts.shape == Shape::Reader {
        return if set.keeper.is_some() {
            Verdict::Failed("a reader network's adapter has a keeper".into())
        } else {
            Verdict::Skipped(
                "a reader acknowledges nothing; its read vouches (§AR-networks.1)".into(),
            )
        };
    }
    let Some(mut keeper) = set.keeper.take() else {
        return Verdict::Failed("a keeper network's adapter has no keeper".into());
    };
    let mut problems = Vec::new();

    // Every acknowledgement follows its commit.
    let delivered = peer.deliver();
    if delivered.is_empty() || !peer.script_session(Scene::Healthy) {
        return Verdict::Failed("the peer cannot deliver in a healthy session".into());
    }
    let played = session::play(keeper.as_mut(), peer, Commits::All).await;
    if played.end.is_none() {
        problems.push("the session did not end in time".into());
    }
    if !played.acked_early.is_empty() {
        problems.push(format!(
            "{} messages were acknowledged before their commit",
            played.acked_early.len()
        ));
    }
    sleep(peer.quiet()).await;
    let committed = played.inbound();
    let stray = peer
        .delivery_acks()
        .iter()
        .filter(|id| delivered.contains(id) && !committed.contains(id))
        .count();
    if stray > 0 {
        problems.push(format!(
            "{stray} messages were acknowledged and never committed"
        ));
    }

    // A refused commit is never acknowledged, and ends the session (§AR-store.5).
    let delivered = peer.deliver();
    if delivered.is_empty() || !peer.script_session(Scene::Healthy) {
        return Verdict::Failed("the peer cannot deliver in a second healthy session".into());
    }
    let refused = session::play(keeper.as_mut(), peer, Commits::RefuseFirstInbound).await;
    match &refused.end {
        Some(SessionEnd::CommitRefused(_)) => {}
        Some(other) => problems.push(format!(
            "after a refused commit the session ended {other:?}"
        )),
        None => problems.push("after a refused commit the session did not end".into()),
    }
    sleep(peer.quiet()).await;
    match &refused.refused {
        Some(id) if peer.delivery_acks().contains(id) => {
            problems.push("a message whose commit was refused was acknowledged".into());
        }
        Some(_) => {}
        None => problems.push("the second session committed no message to refuse".into()),
    }
    Verdict::from_problems(problems)
}
