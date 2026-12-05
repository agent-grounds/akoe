//! The settle check: settle moves the thread at the network or refuses, a
//! repeat answers done, and nothing Akoe reports changes (§FS-interfaces.3.3,
//! §AR-networks.4, §AR-testing.3).
//!
//! An adapter whose facts cannot settle holds the check as a refusal: it
//! offers no settler, and the actor refuses before the network
//! (§AR-networks.2). One that can settle settles a placed thread twice, with
//! no flag set at the peer, and the next reception still finds the thread
//! whole in one conversation, with a reply delivered after the move in it too.
//! An account whose scope reads no archive folder refuses. That the move ran
//! on a connection of its own, with no `STORE`, is the peer's to assert from
//! its log, through what it counts as visible.

use tokio::time::timeout;

use super::Verdict;
use super::peer::ScriptedPeer;
use super::receive::Receiver;
use crate::settle::Settle;

/// The verdict of [`Check::Settle`](super::Check::Settle).
pub(super) async fn check<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Verdict {
    let mut receiver = match Receiver::new(peer) {
        Ok(r) => r,
        Err(why) => return Verdict::Failed(why),
    };
    if !receiver.facts.can_settle {
        return if receiver.set.settler.is_some() {
            Verdict::Failed("the facts say the account cannot settle, yet it has a settler".into())
        } else {
            Verdict::Passed
        };
    }
    let Some(mut settler) = receiver.set.settler.take() else {
        return Verdict::Failed(
            "the facts say the account can settle, and it has no settler".into(),
        );
    };
    let Some(thread) = peer.place_thread() else {
        return Verdict::Failed("the peer places no thread to settle".into());
    };
    let mut problems = Vec::new();
    let whole = |found: &super::receive::Found| {
        let groups: Vec<_> = thread
            .message_ids
            .iter()
            .map(|id| found.group_of(id))
            .collect();
        match groups.first() {
            Some(Some(g)) if groups.iter().all(|x| *x == Some(*g)) => Some(*g),
            _ => None,
        }
    };
    match receiver.receive(peer).await {
        Ok(found) if whole(&found).is_some() => {}
        Ok(_) => return Verdict::Failed("the placed thread was not received whole".into()),
        Err(why) => return Verdict::Failed(why),
    }

    let before = peer.visible_acts().len();
    for attempt in ["the settle", "the repeated settle"] {
        match timeout(peer.deadline(), settler.settle(&thread)).await {
            Ok(Settle::Settled) => {}
            Ok(other) => problems.push(format!("{attempt} answered {other:?}")),
            Err(_) => problems.push(format!("{attempt} did not end in time")),
        }
    }
    let acts = peer.visible_acts();
    if acts.len() > before {
        problems.push(format!(
            "settle set a flag at the peer: {}",
            acts[before..].join(", ")
        ));
    }

    let Some(reply) = peer.reply_to(&thread) else {
        return Verdict::Failed("the peer places no reply to the settled thread".into());
    };
    match receiver.receive(peer).await {
        Ok(found) => match whole(&found) {
            None => problems.push("after settle the thread was not received whole".into()),
            Some(g) if found.group_of(&reply) != Some(g) => {
                problems.push("a reply after settle did not arrive in its thread".into());
            }
            Some(_) => {}
        },
        Err(why) => problems.push(format!("after settle, {why}")),
    }

    match peer.adapter_without_archive() {
        None => problems.push("the peer gives no account without an archive folder".into()),
        Some(mut bare) => match bare.settler.take() {
            // The actor refuses before the network when the facts cannot settle.
            None if bare.facts().is_some_and(|f| !f.can_settle) => {}
            None => problems.push("an account without an archive has no settler to refuse".into()),
            Some(mut s) => match timeout(peer.deadline(), s.settle(&thread)).await {
                Ok(Settle::Refused(_)) => {}
                Ok(other) => {
                    problems.push(format!("without an archive, settle answered {other:?}"))
                }
                Err(_) => problems.push("without an archive, settle did not end in time".into()),
            },
        },
    }
    Verdict::from_problems(problems)
}
