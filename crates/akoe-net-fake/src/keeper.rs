//! The fake network's keeper: a session that commits its scripted events
//! through the sink and acknowledges each message only once it is committed
//! (§AR-networks.2, §FS-record.3.5).
//!
//! Each session numbers a connection of its own, and stamps its lease evidence
//! with the script's monotonic clock, which the test moves (§AR-networks.3).
//! A probe on another connection is never evidence (§FS-record.3.2), and
//! nothing a contact could see is done on reception (§FS-record.5).

use std::time::Duration;

use async_trait::async_trait;

use akoe_net::Keeper;
use akoe_net::lease::{ConnectionId, Frontier};
use akoe_net::sink::{CommitError, EventSink, KeeperEvent, SessionEnd};

use crate::control::Record;
use crate::defects;
use crate::hold::Hold;
use crate::part::FakePart;
use crate::script::{Defect, KeeperStep};

/// How often a session kept open looks for new steps.
const POLL: Duration = Duration::from_millis(5);

impl FakePart {
    /// Commits `event`, acknowledging a message to the network only after the
    /// commit returns; a refused commit is never acknowledged.
    async fn commit(&self, sink: &EventSink, event: KeeperEvent) -> Result<(), CommitError> {
        let inbound = match &event {
            KeeperEvent::Received { message, .. } | KeeperEvent::OwnSent { message, .. } => {
                Some(message.native_id.clone())
            }
            _ => None,
        };
        let early = {
            let mut s = self.script();
            let early = s.has(Defect::AcksBeforeCommit);
            if let Some(id) = &inbound {
                if s.has(Defect::MarksRead) {
                    s.show("read receipt");
                }
                if early {
                    s.acknowledge(id.clone());
                }
            }
            early
        };
        let event = defects::event(&self.script(), event);
        sink.commit(event).await?;
        if let Some(id) = inbound
            && !early
        {
            self.script().acknowledge(id);
        }
        Ok(())
    }

    /// What a step does, read under the script's lock.
    fn step(&self, connection: ConnectionId, step: KeeperStep) -> Act {
        let mut s = self.script();
        match step {
            KeeperStep::Deliver { venue, message } => {
                Act::Commit(Box::new(KeeperEvent::Received { venue, message }))
            }
            KeeperStep::OwnSent { venue, message } => {
                Act::Commit(Box::new(KeeperEvent::OwnSent { venue, message }))
            }
            KeeperStep::Event(event) => Act::Commit(Box::new(event)),
            KeeperStep::CatchUp => Act::Commit(Box::new(KeeperEvent::Frontier(Frontier {
                connection,
                position: s.time(),
            }))),
            KeeperStep::CatchUpTo(position) => {
                Act::Commit(Box::new(KeeperEvent::Frontier(Frontier {
                    connection,
                    position,
                })))
            }
            KeeperStep::Answer => Act::Commit(Box::new(KeeperEvent::Lease {
                connection,
                at: s.mono_time(),
            })),
            KeeperStep::Probe if s.has(Defect::LeaseFromProbe) => {
                Act::Commit(Box::new(KeeperEvent::Lease {
                    connection,
                    at: s.mono_time(),
                }))
            }
            KeeperStep::Probe => Act::Nothing,
            KeeperStep::Advance(d) => {
                s.advance(d);
                Act::Nothing
            }
            KeeperStep::Pause(hold) => Act::Wait(hold),
            KeeperStep::Disconnect(why) => Act::End(SessionEnd::Disconnected(why)),
        }
    }
}

/// What one step of a session does.
enum Act {
    Commit(Box<KeeperEvent>),
    Wait(Hold<()>),
    End(SessionEnd),
    Nothing,
}

#[async_trait]
impl Keeper for FakePart {
    async fn run(&mut self, sink: EventSink) -> SessionEnd {
        let connection = {
            let mut s = self.synced();
            s.sessions += 1;
            let n = if s.has(Defect::ReusesConnection) {
                1
            } else {
                s.sessions
            };
            s.record(Record::Session { connection: n });
            ConnectionId(n)
        };
        loop {
            let next = self.script().keeper_events.pop_front();
            let Some(event) = next else { break };
            if let Err(e) = self.commit(&sink, event).await {
                return SessionEnd::CommitRefused(e);
            }
        }
        loop {
            let (next, keep_open) = {
                let mut s = self.synced();
                (s.keeper_steps.pop_front(), s.keep_open)
            };
            let Some(step) = next else {
                if keep_open {
                    tokio::time::sleep(POLL).await;
                    continue;
                }
                return SessionEnd::Disconnected("the script ended".to_owned());
            };
            match self.step(connection, step) {
                Act::Commit(event) => {
                    if let Err(e) = self.commit(&sink, *event).await {
                        return SessionEnd::CommitRefused(e);
                    }
                }
                Act::Wait(hold) => {
                    hold.wait().await;
                }
                Act::End(end) => return end,
                Act::Nothing => {}
            }
        }
    }
}
