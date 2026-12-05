//! The checks on what a reception records: a native mention of another member
//! decodes as that member's id and selects nothing (§FS-names.1.6), and an
//! edit, a deletion and a time are recorded as §FS-record.6.2 says
//! (§AR-testing.3).
//!
//! The cutter lives in `akoe-units`, which `akoe-net` may not depend on
//! (§AR-crates.1), so "selects nothing" is asserted on what the cutter reads:
//! the message addresses none of the owner's identities natively.

use super::Verdict;
use super::peer::ScriptedPeer;
use super::receive::Receiver;
use crate::facts::EditReporting;

/// The verdict of
/// [`Check::OtherMentionSelectsNothing`](super::Check::OtherMentionSelectsNothing).
pub(super) async fn other_mention<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Verdict {
    let mut receiver = match Receiver::new(peer) {
        Ok(r) => r,
        Err(why) => return Verdict::Failed(why),
    };
    let owner = peer.owner();
    if owner.is_empty() {
        return Verdict::Failed("the peer names no identity of the owner's".into());
    }
    let Some((id, member)) = peer.deliver_mention_of_other() else {
        return Verdict::Skipped("the network has no native mentions".into());
    };
    if owner.contains(&member) {
        return Verdict::Failed("the peer's mentioned member is one of the owner's".into());
    }
    let found = match receiver.receive(peer).await {
        Ok(f) => f,
        Err(why) => return Verdict::Failed(why),
    };
    let Some(message) = found.messages(&id).next() else {
        return Verdict::Failed("the mention was not received".into());
    };
    let mut problems = Vec::new();
    if !message.addressing.mentions.contains(&member) {
        problems.push("the mention was not decoded as the member's id".into());
    }
    if message.addressing.addresses(&owner) {
        problems.push("a mention of another member addresses the owner".into());
    }
    Verdict::from_problems(problems)
}

/// The verdict of [`Check::EditsAndPrecision`](super::Check::EditsAndPrecision).
///
/// A message is placed at the network's finest step and, where the network
/// reports deletions, another beside it; once both are received, the first is
/// edited and the second deleted, and the next reception must show a revision
/// in the author's own words at the first time, and a tombstone without the
/// deleted words.
pub(super) async fn edits_and_precision<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Verdict {
    let mut receiver = match Receiver::new(peer) {
        Ok(r) => r,
        Err(why) => return Verdict::Failed(why),
    };
    let Some((id, at)) = peer.deliver_precise() else {
        return Verdict::Failed("the peer places no message at the network's precision".into());
    };
    let mut problems = Vec::new();
    let step = receiver.facts.precision.step().as_nanos() as i128;
    let second = 1_000_000_000;
    if at.unix_nanos() % step != 0 || (step < second && at.unix_nanos() % second == 0) {
        problems.push("the placed time does not carry exactly the network's finest step".into());
    }
    let reports = |e: EditReporting| matches!(e, EditReporting::Live | EditReporting::Window(_));
    let (edits, deletions) = (
        reports(receiver.facts.edits),
        reports(receiver.facts.deletions),
    );
    let doomed = if deletions {
        peer.deliver().first().cloned()
    } else {
        None
    };
    let first = match receiver.receive(peer).await {
        Ok(f) => f,
        Err(why) => return Verdict::Failed(why),
    };
    let Some(original) = first.messages(&id).next().cloned() else {
        return Verdict::Failed("the precise message was not received".into());
    };
    if original.sent_at != at {
        problems.push(format!(
            "the time {at} was reported as {}",
            original.sent_at
        ));
    }

    let new_words = if edits { peer.edit(&id) } else { None };
    if edits && new_words.is_none() {
        problems.push("the network reports edits and the peer placed none".into());
    }
    let deleted = doomed.filter(|d| peer.delete(d));
    if deletions && deleted.is_none() {
        problems.push("the network reports deletions and the peer placed none".into());
    }
    if new_words.is_none() && deleted.is_none() {
        return Verdict::from_problems(problems);
    }
    let later = match receiver.receive(peer).await {
        Ok(f) => f,
        Err(why) => return Verdict::Failed(why),
    };
    if let Some(words) = new_words {
        match later.revisions.iter().find(|r| r.message == id) {
            None => problems.push("the edit was not recorded as a revision".into()),
            Some(r) if r.words.as_deref() != Some(words.as_str()) => {
                problems.push("the revision's words are not the author's own".into());
            }
            Some(_) => {}
        }
        if later.messages(&id).any(|m| m.sent_at != original.sent_at) {
            problems.push("the edited message lost its first time".into());
        }
    }
    if let Some(gone) = deleted {
        let words = first.messages(&gone).find_map(|m| m.words.clone());
        if words.is_none() {
            problems.push("the message to delete was received without words".into());
        }
        match later.tombstones.iter().find(|t| t.message == gone) {
            None => problems.push("the deletion was not recorded as a tombstone".into()),
            Some(t) if leaks(t.deletion_text.as_deref(), words.as_deref()) => {
                problems.push("the tombstone carries the deleted words".into());
            }
            Some(_) => {}
        }
        if later
            .messages(&gone)
            .any(|m| leaks(m.words.as_deref(), words.as_deref()))
        {
            problems.push("the deleted message was still reported with its words".into());
        }
    }
    Verdict::from_problems(problems)
}

/// Whether `shown` carries the deleted `words`.
fn leaks(shown: Option<&str>, words: Option<&str>) -> bool {
    match (shown, words) {
        (Some(s), Some(w)) if !w.is_empty() => s.contains(w),
        _ => false,
    }
}
