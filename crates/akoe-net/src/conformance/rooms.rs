//! The rooms check: each venue is reported with the room the network's own
//! ids spell, and one venue seen by two accounts is spelled byte for byte the
//! same (§FS-names.3.1, §FS-names.3.2, §AR-networks.7, §AR-testing.3).
//!
//! The peer places a message in a venue of each shape its network has (a
//! group, a direct chat, a thread in a channel, a thread whose parent it
//! withholds) and says which room fact each must carry. Whether the actor then
//! reports a parent-less thread only from a scope that reads every room with
//! `all` is the daemon's to prove, not the adapter's.

use super::Verdict;
use super::peer::ScriptedPeer;
use super::receive::{Found, Receiver};
use crate::observation::RoomFact;
use akoe_model::{NativeId, Network};

/// The verdict of [`Check::Rooms`](super::Check::Rooms).
pub(super) async fn check<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Verdict {
    let mut receiver = match Receiver::new(peer) {
        Ok(r) => r,
        Err(why) => return Verdict::Failed(why),
    };
    let cases = peer.place_rooms();
    if cases.is_empty() {
        return Verdict::Failed("the peer places no venue".into());
    }
    let mut problems = Vec::new();
    let found = match receiver.receive(peer).await {
        Ok(f) => f,
        Err(why) => return Verdict::Failed(why),
    };
    for (id, expected) in &cases {
        match room_of(&found, id) {
            None => problems.push(format!("no message {id} was received")),
            Some(room) if room != expected => {
                problems.push(format!("{id} was reported {room:?}, not {expected:?}"));
            }
            Some(_) => {}
        }
    }

    let second = peer.second_account();
    match (second, receiver.facts.network) {
        (None, Network::Mail) => {}
        (None, _) => problems.push("the peer gives no second account seeing the venues".into()),
        (Some(set), _) => {
            let other = match Receiver::over(peer, set, false) {
                Ok(mut r) => r.receive(peer).await,
                Err(why) => Err(why),
            };
            match other {
                Err(why) => problems.push(format!("the second account: {why}")),
                Ok(other) => {
                    for (id, _) in &cases {
                        let (a, b) = (room_of(&found, id), room_of(&other, id));
                        if spelled(a) != spelled(b) {
                            problems.push(format!("{id} is spelled differently by two accounts"));
                        }
                    }
                }
            }
        }
    }
    Verdict::from_problems(problems)
}

/// The room fact of the conversation holding `id`.
fn room_of<'a>(found: &'a Found, id: &NativeId) -> Option<&'a RoomFact> {
    found.group_of(id).map(|g| &found.groups[g].0.room)
}

/// A room fact as the bytes ephor matches on.
fn spelled(fact: Option<&RoomFact>) -> Option<String> {
    fact.map(|f| match f {
        RoomFact::In(room) => room.to_string(),
        RoomFact::Direct => "direct".to_owned(),
        RoomFact::ParentUnknown => "parent unknown".to_owned(),
    })
}
