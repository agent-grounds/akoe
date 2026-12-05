//! The event sink a keeper commits through, and the events it commits
//! (§AR-networks.2).
//!
//! `EventSink::commit(event)` returns only after the actor has committed the
//! event to the store, so a keeper acknowledges a message to its network only
//! once it is in the record (§FS-record.3.5). The actor reads the other end,
//! an [`EventInbox`], and answers each [`PendingEvent`] once its transaction
//! committed.

use tokio::sync::{mpsc, oneshot};

use crate::lease::{ConnectionId, Frontier, MonoTime};
use crate::observation::VenueFact;
use akoe_model::message::{ObservedMessage, Reaction, Revision, Tombstone};
use akoe_model::{Interval, NativeId, PersonId};

/// One fact a keeper's session produced (§AR-networks.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeeperEvent {
    /// A message received from someone else.
    Received {
        /// Its chat or group.
        venue: VenueFact,
        /// The message.
        message: ObservedMessage,
    },
    /// The owner's message from another client (§FS-record.6.1).
    OwnSent {
        /// Its chat or group.
        venue: VenueFact,
        /// The message.
        message: ObservedMessage,
    },
    /// New words for a known message.
    Edited(Revision),
    /// A known message deleted.
    Deleted(Tombstone),
    /// A reaction added or removed.
    Reaction(Reaction),
    /// A native task's state, from an adapter whose `has_tasks` is true.
    Task {
        /// The message tracked as a task.
        message: NativeId,
        /// Open or resolved.
        state: akoe_model::message::TaskState,
    },
    /// Network evidence on the receiving connection (§AR-networks.3).
    Lease {
        /// The connection it came on.
        connection: ConnectionId,
        /// When, on the monotonic clock.
        at: MonoTime,
    },
    /// The committed catch-up position (§AR-networks.3).
    Frontier(Frontier),
    /// An interval the session cannot recover (§FS-record.3.4).
    Gap(Interval),
    /// Another form of a person the network revealed, such as the number
    /// behind a LID; it joins as an alias and the first form stays
    /// (§FS-names.4.4).
    PersonAlias {
        /// The form first reported.
        person: PersonId,
        /// The form revealed.
        alias: PersonId,
    },
}

/// Why the actor could not commit an event; the keeper stops its session
/// rather than acknowledge it (§AR-store.5).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    /// The actor is gone.
    #[error("the account's actor is gone")]
    Closed,
    /// The store refused the commit, such as on a full quota.
    #[error("the commit was refused: {0}")]
    Refused(String),
}

/// How a keeper's session ended (§AR-networks.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEnd {
    /// The connection closed or failed; the actor reconnects with a backoff
    /// (§AR-overview.5). The reason carries no content (§FS-privacy.2.3).
    Disconnected(String),
    /// A commit was refused, so the session stopped as if Akoe were down.
    CommitRefused(CommitError),
}

/// The keeper's end of the channel.
#[derive(Debug, Clone)]
pub struct EventSink {
    tx: mpsc::Sender<PendingEvent>,
}

/// The actor's end of the channel.
#[derive(Debug)]
pub struct EventInbox {
    rx: mpsc::Receiver<PendingEvent>,
}

/// An event waiting for the actor's commit.
#[derive(Debug)]
pub struct PendingEvent {
    /// The event.
    pub event: KeeperEvent,
    done: oneshot::Sender<Result<(), CommitError>>,
}

/// A sink and its inbox, holding up to `capacity` events not yet taken.
pub fn event_channel(capacity: usize) -> (EventSink, EventInbox) {
    let (tx, rx) = mpsc::channel(capacity);
    (EventSink { tx }, EventInbox { rx })
}

impl EventSink {
    /// Hands `event` to the actor and returns once the actor has committed it.
    pub async fn commit(&self, event: KeeperEvent) -> Result<(), CommitError> {
        let (done, wait) = oneshot::channel();
        self.tx
            .send(PendingEvent { event, done })
            .await
            .map_err(|_| CommitError::Closed)?;
        wait.await.map_err(|_| CommitError::Closed)?
    }
}

impl EventInbox {
    /// The next event, or `None` once every sink is dropped.
    pub async fn recv(&mut self) -> Option<PendingEvent> {
        self.rx.recv().await
    }
}

impl PendingEvent {
    /// Tells the keeper its event is committed.
    pub fn committed(self) {
        let _ = self.done.send(Ok(()));
    }

    /// Tells the keeper its event could not be committed.
    pub fn refused(self, why: CommitError) {
        let _ = self.done.send(Err(why));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gap() -> KeeperEvent {
        KeeperEvent::Gap(Interval {
            from: "2026-12-01T08:00:00Z".parse().unwrap(),
            to: "2026-12-01T11:00:00Z".parse().unwrap(),
        })
    }

    #[tokio::test]
    async fn commit_returns_only_after_the_actor_committed() {
        let (sink, mut inbox) = event_channel(4);
        let keeper = tokio::spawn(async move { sink.commit(gap()).await });
        let pending = inbox.recv().await.unwrap();
        assert_eq!(pending.event, gap());
        assert!(!keeper.is_finished());
        pending.committed();
        assert_eq!(keeper.await.unwrap(), Ok(()));
    }

    #[tokio::test]
    async fn a_refused_or_lost_commit_is_an_error() {
        let (sink, mut inbox) = event_channel(4);
        let s2 = sink.clone();
        let refused = tokio::spawn(async move { s2.commit(gap()).await });
        inbox
            .recv()
            .await
            .unwrap()
            .refused(CommitError::Refused("quota".into()));
        assert_eq!(
            refused.await.unwrap(),
            Err(CommitError::Refused("quota".into()))
        );
        drop(inbox);
        assert_eq!(sink.commit(gap()).await, Err(CommitError::Closed));
    }
}
