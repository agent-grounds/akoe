//! The cut itself: which unit a newly recorded message joins, which unit
//! seals before it and why, and what the actor commits with the record
//! (§AR-crates.1, §FS-names.1.5, §FS-names.1.6).
//!
//! [`Stream::record`] is called once per message, in the transaction that
//! records it, and [`Stream::check`] whenever the frontier moves or the
//! configuration changes, so a unit seals as soon as the account vouches for
//! its close (§AR-overview.4.1). Both change the [`Stream`] they are given as
//! they return the [`Cut`] or [`Sealed`] to commit, so a batch of records is
//! cut in order. A membership is written once and never revised: only a
//! message with no unit ever gains one (§AR-store.2.1).

use akoe_model::NativeId;
use akoe_model::{Seal, SealReason, Timestamp, UnitKind, UnitOrdinal};

use crate::close;
use crate::reading::{Moment, Reading};
use crate::record::{Message, Recorded, Unit};
use crate::stream::Stream;

/// Where a newly recorded message went (§FS-names.1.5, §FS-names.1.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// It joined the open unit.
    Joined(UnitOrdinal),
    /// It opened the next unit, whose first member it is.
    Opened(UnitOrdinal),
    /// It joined no unit yet: room traffic in the open exchange, which a
    /// later answer of the owner's in it brings in (§FS-names.1.6).
    Waiting(UnitOrdinal),
    /// It joins no unit: room traffic while no exchange is open, or the
    /// owner's message with none open (§FS-names.1.6, §AR-ledger.3).
    Outside,
    /// It is dated before the scope's start date (§FS-record.7).
    BeforeStart,
    /// It belongs to a native thread alone (§FS-names.1.5).
    InThread,
    /// Its room is read `none`, or no scope holds the stream
    /// (§FS-record.7.1, §FS-names.6).
    Unread,
    /// The stream already holds it, so its membership stands
    /// (§AR-store.2.1, §AR-ledger.3).
    Known,
}

impl Placement {
    /// The placement as one word, which a log may carry (§FS-privacy.3).
    pub fn word(self) -> &'static str {
        match self {
            Placement::Joined(_) => "joined",
            Placement::Opened(_) => "opened",
            Placement::Waiting(_) => "waiting",
            Placement::Outside => "outside",
            Placement::BeforeStart => "before-start",
            Placement::InThread => "in-thread",
            Placement::Unread => "unread",
            Placement::Known => "known",
        }
    }
}

/// A message's membership, to be written once (§AR-store.2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Join {
    /// The message.
    pub message: NativeId,
    /// The unit it joins.
    pub unit: UnitOrdinal,
}

/// A unit that sealed, and when and why (§AR-store.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sealed {
    /// The unit.
    pub unit: UnitOrdinal,
    /// When and why.
    pub seal: Seal,
}

/// What the actor commits with a message's record (§AR-crates.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    /// Where the message went.
    pub placement: Placement,
    /// The open unit, if it sealed before the message.
    pub sealed: Option<Sealed>,
    /// The unit the message opened, if it opened one.
    pub opened: Option<Unit>,
    /// The memberships to write, in recording order: the message itself, and
    /// for an owner's answer in an exchange the room messages it brings in.
    pub joins: Vec<Join>,
}

impl Cut {
    fn new(placement: Placement, sealed: Option<Sealed>) -> Self {
        Self {
            placement,
            sealed,
            opened: None,
            joins: Vec::new(),
        }
    }
}

impl Stream {
    /// Records a message first observed, and returns what to commit with it:
    /// any seal of the open unit before it, any unit it opens, and the
    /// memberships it writes (§FS-names.1.5, §FS-names.1.6). The actor records
    /// a read's new messages in the order they were sent, and every message,
    /// whatever unit it joins, is kept in the stream's records.
    pub fn record(&mut self, message: Message, reading: &Reading, at: Moment) -> Cut {
        if self.get(&message.id).is_some() {
            return Cut::new(Placement::Known, None);
        }
        if message.in_thread {
            return self.keep(message, Cut::new(Placement::InThread, None));
        }
        if !reading.admits(message.at) {
            return self.keep(message, Cut::new(Placement::BeforeStart, None));
        }
        // A close counts before this message only if it fell before it was sent.
        let limit = at.horizon().map(|h| h.min(message.at));
        let sealed = self.seal_open(reading, limit, at.now);
        let cut = Cut::new(Placement::Unread, sealed);
        match (reading.cuts(), self.open().map(|u| u.ordinal)) {
            (None, _) => self.keep(message, cut),
            (Some(UnitKind::Exchange), Some(n)) => self.in_exchange(message, n, reading, cut),
            (Some(UnitKind::Exchange), None) if message.addresses_owner && !message.mine => {
                self.open_unit(message, UnitKind::Exchange, reading, cut)
            }
            (Some(UnitKind::Exchange), None) => {
                let cut = Cut::new(Placement::Outside, cut.sealed);
                self.keep(message, cut)
            }
            (Some(_), Some(n)) => self.join(message, n, cut),
            (Some(kind), None) => self.open_unit(message, kind, reading, cut),
        }
    }

    /// Seals the open unit if the account now vouches for its close, or if
    /// its mode or scope is no longer the stream's (§FS-names.1.5,
    /// §FS-names.6).
    pub fn check(&mut self, reading: &Reading, at: Moment) -> Option<Sealed> {
        self.seal_open(reading, at.horizon(), at.now)
    }

    /// The natural close first, at the time it held, then a forced seal now.
    fn seal_open(
        &mut self,
        reading: &Reading,
        limit: Option<Timestamp>,
        now: Timestamp,
    ) -> Option<Sealed> {
        let open = self.open()?;
        let n = open.ordinal;
        let seal = match close::closed_by(self, n, reading.quiet, limit) {
            Some(at) => Seal {
                at,
                reason: SealReason::Closed,
            },
            None => Seal {
                at: now,
                reason: forced(open, reading)?,
            },
        };
        let unit = self.units.last_mut()?;
        unit.seal = Some(seal);
        Some(Sealed { unit: n, seal })
    }

    /// An exchange is open: the owner's answer joins and brings in the room
    /// messages since the previous answer, a message addressing the owner
    /// joins, and other traffic waits (§FS-names.1.6).
    fn in_exchange(
        &mut self,
        message: Message,
        n: UnitOrdinal,
        reading: &Reading,
        cut: Cut,
    ) -> Cut {
        if message.mine {
            let mut cut = cut;
            cut.joins = self.bring_in(n, reading);
            return self.join(message, n, cut);
        }
        if message.addresses_owner {
            return self.join(message, n, cut);
        }
        let cut = Cut::new(Placement::Waiting(n), cut.sealed);
        self.keep(message, cut)
    }

    /// Gives unit `n` the room messages recorded since the owner's previous
    /// answer in it, or since its opening message, that no unit holds; none
    /// recorded before it opened (§FS-names.1.6, §AR-store.2.1).
    fn bring_in(&mut self, n: UnitOrdinal, reading: &Reading) -> Vec<Join> {
        let opening = self.messages.iter().position(|r| r.unit == Some(n));
        let answer = self
            .messages
            .iter()
            .rposition(|r| r.unit == Some(n) && r.message.mine);
        let Some(from) = answer.max(opening) else {
            return Vec::new();
        };
        let mut joins = Vec::new();
        for r in &mut self.messages[from + 1..] {
            let m = &r.message;
            if r.unit.is_none() && !m.in_thread && reading.admits(m.at) {
                r.unit = Some(n);
                joins.push(Join {
                    message: m.id.clone(),
                    unit: n,
                });
            }
        }
        joins
    }

    fn open_unit(&mut self, message: Message, kind: UnitKind, reading: &Reading, cut: Cut) -> Cut {
        let unit = Unit {
            ordinal: self.next_ordinal(),
            kind,
            opened_at: message.at,
            mode: reading.mode,
            scope: reading.scope.clone(),
            seal: None,
        };
        let n = unit.ordinal;
        self.units.push(unit.clone());
        let mut cut = self.join(message, n, cut);
        cut.placement = Placement::Opened(n);
        cut.opened = Some(unit);
        cut
    }

    fn join(&mut self, message: Message, n: UnitOrdinal, mut cut: Cut) -> Cut {
        cut.placement = Placement::Joined(n);
        cut.joins.push(Join {
            message: message.id.clone(),
            unit: n,
        });
        self.messages.push(Recorded {
            message,
            unit: Some(n),
        });
        cut
    }

    /// Records a message with no unit; it still advances the conversation's
    /// generation, which the actor writes (§FS-names.1.6, §AR-ledger.5).
    fn keep(&mut self, message: Message, cut: Cut) -> Cut {
        self.messages.push(Recorded {
            message,
            unit: None,
        });
        cut
    }
}

/// Why the open unit must seal by force: the scope that holds the stream, or
/// the room's attention mode, is not the one it opened under (§FS-names.6).
fn forced(open: &Unit, reading: &Reading) -> Option<SealReason> {
    if !reading.held || open.scope != reading.scope {
        Some(SealReason::Scope)
    } else if open.mode != reading.mode {
        Some(SealReason::Mode)
    } else {
        None
    }
}
