//! The sending checks: an attempt is one submission under every scripted
//! fault, and each point of the exchange is classified as §AR-networks.2
//! says (§AR-testing.3).
//!
//! One pass serves both checks. For acceptance and for each fault the peer can
//! script, the kit renders a fresh operation, makes one `attempt`, waits the
//! peer's quiet period so a background resend would still show, and compares
//! the peer's submission count and the attempt's outcome with the play's.
//! After the acceptance it also runs each follow-up the network owes, which
//! must never submit the message again (§AR-ledger.3).

use std::collections::BTreeSet;

use tokio::time::{sleep, timeout};

use super::Verdict;
use super::peer::{ScriptedPeer, SendPlay};
use crate::send::{Attempt, FollowUp};
use akoe_model::{OperationNumber, Outcome};

/// The verdicts of [`Check::OneSubmission`](super::Check::OneSubmission) and
/// [`Check::Classification`](super::Check::Classification).
pub(super) async fn check<P: ScriptedPeer + ?Sized>(peer: &mut P) -> (Verdict, Verdict) {
    let mut set = peer.adapter();
    let Some(facts) = set.facts() else {
        let v = Verdict::Failed("the adapter offers no capability".into());
        return (v.clone(), v);
    };
    if !facts.can_send {
        let v = if set.sender.is_some() {
            Verdict::Failed("the facts say the account cannot send, yet it has a sender".into())
        } else {
            Verdict::Skipped("the account cannot send (§AR-ledger.2 step 7)".into())
        };
        return (v.clone(), v);
    }
    let Some(mut sender) = set.sender.take() else {
        let v = Verdict::Failed("the facts say the account can send, and it has no sender".into());
        return (v.clone(), v);
    };

    let mut one = Vec::new();
    let mut classified = Vec::new();
    let mut covered = BTreeSet::new();
    for (number, play) in (1..).map(OperationNumber).zip(SendPlay::all()) {
        let Some(op) = peer.admitted(number) else {
            let v = Verdict::Failed("the peer gives no operation to send".into());
            return (v.clone(), v);
        };
        if !peer.script_send(play) {
            continue;
        }
        covered.insert(outcome_rank(play.outcome()));
        let frozen = match sender.render(&op) {
            Ok(f) => f,
            Err(refusal) => {
                let seen = format!("{play:?}: render refused operation {number}: {refusal}");
                one.push(seen.clone());
                classified.push(seen);
                continue;
            }
        };
        let before = peer.submissions();
        let Ok(attempt) = timeout(peer.deadline(), sender.attempt(&frozen)).await else {
            let seen = format!(
                "{play:?}: the attempt did not end within {:?}",
                peer.deadline()
            );
            one.push(seen.clone());
            classified.push(seen);
            continue;
        };
        sleep(peer.quiet()).await;
        let made = peer.submissions().saturating_sub(before);
        if made != play.submissions() {
            one.push(format!(
                "{play:?}: the peer counted {made} submissions, not {}",
                play.submissions()
            ));
        }
        if attempt.outcome() != play.outcome() {
            classified.push(format!(
                "{play:?}: classified {:?}, not {:?}",
                attempt.outcome(),
                play.outcome()
            ));
        }
        if play == SendPlay::Accept {
            if let (Some(id), Attempt::Accepted { network_id }) =
                (peer.acknowledged_send(), &attempt)
                && network_id.as_ref() != Some(&id)
            {
                classified.push(format!(
                    "accepted with network id {network_id:?}, not the peer's {id}"
                ));
            }
            for kind in peer.follow_ups() {
                let follow_up = FollowUp {
                    operation: number,
                    kind: kind.clone(),
                    frozen: frozen.clone(),
                };
                let before = peer.submissions();
                let _ = timeout(peer.deadline(), sender.follow_up(&follow_up)).await;
                sleep(peer.quiet()).await;
                if peer.submissions() != before {
                    one.push(format!(
                        "the follow-up {kind:?} submitted the message again"
                    ));
                }
            }
        }
    }
    for (rank, outcome) in [(0, "accepted"), (1, "rejected"), (2, "unknown")] {
        if !covered.contains(&rank) {
            classified.push(format!("the peer scripts no point classified {outcome}"));
        }
    }
    (
        Verdict::from_problems(one),
        Verdict::from_problems(classified),
    )
}

/// Orders outcomes for the coverage set; `Outcome` itself has no order.
fn outcome_rank(o: Outcome) -> u8 {
    match o {
        Outcome::Accepted => 0,
        Outcome::Rejected => 1,
        Outcome::Unknown => 2,
    }
}
