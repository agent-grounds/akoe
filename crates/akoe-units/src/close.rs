//! The close rule, applied to a unit's members (§FS-names.1.5, §FS-names.1.6).
//!
//! A unit closes once three things hold: one of the owner's identities had
//! the last word, by its last member or by a reaction on it; no member's
//! native task is open; and the quiet period has passed since the later of
//! that last member and the owner's reaction on it. Quiet counts only as far
//! as Akoe vouches, so the actor asks with the horizon of a [`Moment`].
//!
//! [`Moment`]: crate::Moment

use std::time::Duration;

use akoe_model::message::TaskState;
use akoe_model::{Timestamp, UnitOrdinal};

use crate::stream::Stream;

/// When the close rule first holds for unit `n` with no further message
/// joining it, or `None` while the last word is not the owner's or a member's
/// task is open (§FS-names.1.5).
pub(crate) fn close_time(stream: &Stream, n: UnitOrdinal, quiet: Duration) -> Option<Timestamp> {
    let members: Vec<_> = stream.members(n).collect();
    if members.iter().any(|m| m.task == Some(TaskState::Open)) {
        return None;
    }
    // The last member by time; of equal times, the one recorded last.
    let last = members.iter().copied().max_by_key(|m| m.at)?;
    let reacted = stream
        .reactions
        .iter()
        .filter(|r| r.on == last.id)
        .map(|r| r.at)
        .max();
    // §FS-names.1.6: quiet runs from the later of the last member and the owner's reaction on it.
    let word = match (last.mine, reacted) {
        (_, Some(r)) => r.max(last.at),
        (true, None) => last.at,
        (false, None) => return None,
    };
    let resolved = members
        .iter()
        .filter(|m| m.task == Some(TaskState::Resolved))
        .filter_map(|m| m.task_since)
        .max();
    let quiet_end = word.plus(quiet);
    Some(resolved.map_or(quiet_end, |r| r.max(quiet_end)))
}

/// When unit `n` closed, if the close rule held at or before `limit`, the
/// furthest point Akoe vouches for (§FS-names.1.5, §AR-overview.4.1).
pub(crate) fn closed_by(
    stream: &Stream,
    n: UnitOrdinal,
    quiet: Duration,
    limit: Option<Timestamp>,
) -> Option<Timestamp> {
    let limit = limit?;
    close_time(stream, n, quiet).filter(|&at| at <= limit)
}
