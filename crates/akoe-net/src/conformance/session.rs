//! The kit's stand-in for the account's actor during one keeper session: it
//! commits each event the keeper hands the sink, in order, and notes what the
//! peer had acknowledged before each commit (§AR-networks.2, §FS-record.3.5).

use std::cell::RefCell;

use tokio::time::{sleep, timeout};

use super::peer::ScriptedPeer;
use crate::adapter::Keeper;
use crate::lease::ConnectionId;
use crate::sink::{CommitError, KeeperEvent, SessionEnd, event_channel};
use akoe_model::NativeId;

/// What the kit asks of its commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Commits {
    /// Commit every event.
    All,
    /// Refuse the first inbound message's commit, as a full quota does
    /// (§AR-store.5), and commit the rest.
    RefuseFirstInbound,
}

/// One session as the kit saw it.
#[derive(Debug, Default)]
pub(super) struct Played {
    /// Every event committed, in order; a refused one is not among them.
    pub events: Vec<KeeperEvent>,
    /// How the session ended; `None` when it did not end within the deadline.
    pub end: Option<SessionEnd>,
    /// Messages the peer saw acknowledged before the kit committed them.
    pub acked_early: Vec<NativeId>,
    /// The message whose commit the kit refused.
    pub refused: Option<NativeId>,
}

impl Played {
    /// The native ids of the inbound messages committed.
    pub fn inbound(&self) -> Vec<&NativeId> {
        self.events.iter().filter_map(inbound_id).collect()
    }

    /// The connection the session caught up on: its receiving connection.
    pub fn receiving(&self) -> Vec<ConnectionId> {
        let mut seen: Vec<ConnectionId> = Vec::new();
        for e in &self.events {
            if let KeeperEvent::Frontier(f) = e
                && !seen.contains(&f.connection)
            {
                seen.push(f.connection);
            }
        }
        seen
    }

    /// The connections the session's lease evidence named, in order.
    pub fn evidence(&self) -> Vec<ConnectionId> {
        self.events
            .iter()
            .filter_map(|e| match e {
                KeeperEvent::Lease { connection, .. } => Some(*connection),
                _ => None,
            })
            .collect()
    }
}

/// The message a `Received` or `OwnSent` carries.
pub(super) fn inbound_id(event: &KeeperEvent) -> Option<&NativeId> {
    match event {
        KeeperEvent::Received { message, .. } | KeeperEvent::OwnSent { message, .. } => {
            Some(&message.native_id)
        }
        _ => None,
    }
}

/// Runs one session of `keeper` against the peer, committing as `commits`
/// says, until the session ends or the peer's deadline passes.
pub(super) async fn play<P: ScriptedPeer + ?Sized>(
    keeper: &mut dyn Keeper,
    peer: &P,
    commits: Commits,
) -> Played {
    let (sink, mut inbox) = event_channel(16);
    let played = RefCell::new(Played::default());
    let actor = async {
        while let Some(pending) = inbox.recv().await {
            if let Some(id) = inbound_id(&pending.event).cloned() {
                sleep(peer.quiet()).await;
                let mut p = played.borrow_mut();
                if peer.delivery_acks().contains(&id) {
                    p.acked_early.push(id.clone());
                }
                if commits == Commits::RefuseFirstInbound && p.refused.is_none() {
                    p.refused = Some(id);
                    drop(p);
                    pending.refused(CommitError::Refused("the record quota is full".into()));
                    continue;
                }
            }
            played.borrow_mut().events.push(pending.event.clone());
            pending.committed();
        }
    };
    let session = async { tokio::join!(keeper.run(sink), actor).0 };
    let end = timeout(peer.deadline(), session).await.ok();
    let mut played = played.into_inner();
    played.end = end;
    played
}
