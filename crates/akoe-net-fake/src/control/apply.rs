//! Applying an account directory's commands to the fake's script, and
//! appending what the fake saw to its records (§AR-testing.4).
//!
//! The commands file is read whole at each call and only lines past the last
//! one applied are applied, so a test may append at any time; a line not yet
//! ended by a newline waits for the next call. A line that does not parse is
//! skipped and recorded as malformed, so a test sees its own mistake.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use akoe_model::diagnosis::SettleRefusal;
use akoe_model::{Outcome, Room};
use akoe_net::conformance::SendFault;
use akoe_net::observation::{ObservedConversation, RoomFact, Venue, VenueFact};
use akoe_net::send::{Attempt, Transient};
use akoe_net::settle::Settle;
use akoe_net::sink::KeeperEvent;

use super::{COMMANDS, Command, FaultPoint, FileStep, FileVenue, RECORDS, Record, SettleAnswer};
use crate::hold::{Release, hold};
use crate::script::{KeeperStep, Play, Script};

/// The account directory a fake follows, and how far it has read it.
#[derive(Debug)]
pub struct Control {
    dir: PathBuf,
    applied: usize,
    hangs: VecDeque<Release<Attempt>>,
    read_hangs: VecDeque<Release<()>>,
    header_hangs: VecDeque<Release<bool>>,
    follow_up_hangs: VecDeque<Release<()>>,
}

impl Control {
    /// Follows the commands in `dir`, from the first.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            applied: 0,
            hangs: VecDeque::new(),
            read_hangs: VecDeque::new(),
            header_hangs: VecDeque::new(),
            follow_up_hangs: VecDeque::new(),
        }
    }

    /// The account directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Script {
    /// Applies the commands appended since the last call.
    pub(crate) fn sync(&mut self) {
        let Some(mut control) = self.control.take() else {
            return;
        };
        let text = std::fs::read_to_string(control.dir.join(COMMANDS)).unwrap_or_default();
        let mut lines: Vec<&str> = text.split('\n').collect();
        lines.pop(); // an unended last line waits for its newline
        for (i, line) in lines.iter().enumerate().skip(control.applied) {
            control.applied = i + 1;
            let applied = serde_json::from_str(line)
                .ok()
                .and_then(|c| self.apply(c, &mut control));
            if applied.is_none() {
                let path = control.dir.join(RECORDS);
                let _ = super::append(&path, &Record::Malformed { line: i + 1 });
            }
        }
        self.control = Some(control);
    }

    /// Appends `record` to the account directory's records, if followed.
    pub(crate) fn record(&self, record: Record) {
        if let Some(c) = &self.control {
            let _ = super::append(&c.dir.join(RECORDS), &record);
        }
    }

    fn apply(&mut self, command: Command, control: &mut Control) -> Option<()> {
        match command {
            Command::Mailbox { conversation: c } => self.mailbox.push(ObservedConversation {
                venue: venue(c.venue)?,
                selected: true,
                messages: c.messages,
                reactions: c.reactions,
                revisions: c.revisions,
                tombstones: c.tombstones,
            }),
            Command::ReadFails { what } => self
                .observations
                .push_back(Err(akoe_net::observation::ReadFailure::incomplete(what))),
            Command::Accept { network_id } => self
                .plays
                .push_back(Play::Answer(Attempt::Accepted { network_id })),
            Command::Reject { why } => self
                .plays
                .push_back(Play::Answer(Attempt::Rejected { why })),
            Command::Unknown { why } => {
                self.plays.push_back(Play::Answer(Attempt::Unknown { why }))
            }
            Command::Fault { point } => self.plays.push_back(Play::Fault(fault(point))),
            Command::Hang => {
                let (h, r) = hold();
                self.plays.push_back(Play::Hang(h));
                control.hangs.push_back(r);
            }
            Command::Release {
                outcome,
                network_id,
            } => control.hangs.pop_front()?.release(match outcome {
                Outcome::Accepted => Attempt::Accepted { network_id },
                Outcome::Rejected => Attempt::Rejected {
                    why: "the network refused the message".to_owned(),
                },
                Outcome::Unknown => Attempt::Unknown {
                    why: "no answer came".to_owned(),
                },
            }),
            Command::HangRead => {
                let (h, r) = hold();
                self.read_holds.push_back(h);
                control.read_hangs.push_back(r);
            }
            Command::ReleaseRead => control.read_hangs.pop_front()?.go(),
            Command::HangHeaders => {
                let (h, r) = hold();
                self.header_holds.push_back(h);
                control.header_hangs.push_back(r);
            }
            Command::ReleaseHeaders { finished } => {
                control.header_hangs.pop_front()?.release(finished)
            }
            Command::HangFollowUp => {
                let (h, r) = hold();
                self.follow_up_holds.push_back(h);
                control.follow_up_hangs.push_back(r);
            }
            Command::ReleaseFollowUp => control.follow_up_hangs.pop_front()?.go(),
            Command::FollowUpFails { why } => self.follow_ups.push_back(Err(Transient(why))),
            Command::Settle { answer } => self.settles.push_back(match answer {
                SettleAnswer::Settled => Settle::Settled,
                SettleAnswer::NoMove => Settle::Refused(SettleRefusal::NoMove),
                SettleAnswer::NoArchiveFolder => Settle::Refused(SettleRefusal::NoArchiveFolder),
                SettleAnswer::Failed => Settle::Failed("the move did not finish".to_owned()),
            }),
            Command::Step { step } => self.keeper_steps.push_back(keeper_step(step)?),
            Command::KeepOpen { open } => self.keep_open = open,
            Command::Advance { millis } => self.advance(Duration::from_millis(millis)),
        }
        Some(())
    }
}

/// The venue a file spells, or `None` for a room that is not canonical.
fn venue(file: FileVenue) -> Option<VenueFact> {
    let room = |room: Option<String>| -> Option<RoomFact> {
        Some(match room {
            Some(r) => RoomFact::In(r.parse::<Room>().ok()?),
            None => RoomFact::Direct,
        })
    };
    let (venue, room, aliases, name) = match file {
        FileVenue::MailThread { aliases } => (Venue::MailThread, RoomFact::Direct, aliases, None),
        FileVenue::Stream { id, room: r, name } => (Venue::Stream { id }, room(r)?, vec![], name),
        FileVenue::Thread {
            id,
            parent_unknown: true,
            ..
        } => (Venue::Thread { id }, RoomFact::ParentUnknown, vec![], None),
        FileVenue::Thread { id, room: r, .. } => (Venue::Thread { id }, room(r)?, vec![], None),
    };
    Some(VenueFact {
        venue,
        room,
        aliases,
        name,
        link: None,
    })
}

fn fault(point: FaultPoint) -> SendFault {
    match point {
        FaultPoint::Unreachable => SendFault::Unreachable,
        FaultPoint::Handshake => SendFault::Handshake,
        FaultPoint::Destination => SendFault::Destination,
        FaultPoint::Content => SendFault::Content,
        FaultPoint::Transfer => SendFault::Transfer,
        FaultPoint::Reset => SendFault::Reset,
        FaultPoint::Silence => SendFault::Silence,
    }
}

fn keeper_step(step: FileStep) -> Option<KeeperStep> {
    Some(match step {
        FileStep::Deliver { venue: v, message } => KeeperStep::Deliver {
            venue: venue(v)?,
            message: *message,
        },
        FileStep::OwnSent { venue: v, message } => KeeperStep::OwnSent {
            venue: venue(v)?,
            message: *message,
        },
        FileStep::Edited(r) => KeeperStep::Event(KeeperEvent::Edited(r)),
        FileStep::Deleted(t) => KeeperStep::Event(KeeperEvent::Deleted(t)),
        FileStep::Reaction(r) => KeeperStep::Event(KeeperEvent::Reaction(r)),
        FileStep::Gap(i) => KeeperStep::Event(KeeperEvent::Gap(i)),
        FileStep::CatchUp => KeeperStep::CatchUp,
        FileStep::CatchUpTo { position } => KeeperStep::CatchUpTo(position),
        FileStep::Answer => KeeperStep::Answer,
        FileStep::Probe => KeeperStep::Probe,
        FileStep::Disconnect { why } => KeeperStep::Disconnect(why),
    })
}
