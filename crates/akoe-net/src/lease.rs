//! The vouching lease the actor keeps per keeper account, built only from the
//! receiving session's own evidence (§AR-networks.3, §FS-record.3.2).
//!
//! Granted when the session has connected, caught up to a committed frontier
//! and produced fresh network evidence; renewed by each new piece of evidence
//! on that same connection; lost when the newest evidence is older than the
//! maximum lease age on a monotonic clock (§FS-record.3.7), when the session
//! ends, or when a gap is found. Evidence from any other connection counts for
//! nothing. The clock is passed in, so every rule is tested without waiting.

use std::time::Duration;

use akoe_model::Timestamp;
use akoe_model::diagnosis::CannotVouch;

/// A point on a clock that never jumps: the time since some fixed origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonoTime(pub Duration);

/// One receiving connection of a keeper's session, numbered by the keeper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnectionId(pub u64);

/// The committed catch-up position: every message up to `position` is in the
/// record. It also bounds a unit's quiet (§AR-networks.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frontier {
    /// The connection that caught up.
    pub connection: ConnectionId,
    /// How far, in the network's time.
    pub position: Timestamp,
}

/// An account's maximum lease age (§FS-record.3.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxLeaseAge(pub Duration);

impl MaxLeaseAge {
    /// The default: twice the interval of the keeper's own harmless exchange.
    pub fn twice(exchange_interval: Duration) -> Self {
        Self(exchange_interval * 2)
    }
}

/// Whether the account vouches now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseStatus {
    /// Held, up to this committed frontier.
    Held(Frontier),
    /// Not held, and why.
    NotHeld(CannotVouch),
}

#[derive(Debug, Clone)]
struct Session {
    connection: ConnectionId,
    frontier: Option<Frontier>,
    newest: Option<MonoTime>,
    lost_to_gap: bool,
}

/// One keeper account's lease (§AR-networks.3).
#[derive(Debug, Clone)]
pub struct Lease {
    max_age: MaxLeaseAge,
    session: Option<Session>,
    ended: bool,
}

impl Lease {
    /// A lease not yet held, as every keeper starts after a restart
    /// (§FS-record.3.2).
    pub fn new(max_age: MaxLeaseAge) -> Self {
        Self {
            max_age,
            session: None,
            ended: false,
        }
    }

    /// A new receiving connection: whatever an older one earned is gone.
    pub fn connected(&mut self, connection: ConnectionId) {
        self.session = Some(Session {
            connection,
            frontier: None,
            newest: None,
            lost_to_gap: false,
        });
        self.ended = false;
    }

    fn current(&mut self, connection: ConnectionId) -> Option<&mut Session> {
        self.session.as_mut().filter(|s| s.connection == connection)
    }

    /// The connection committed its catch-up frontier.
    pub fn frontier(&mut self, frontier: Frontier) {
        if let Some(s) = self.current(frontier.connection) {
            s.frontier = Some(frontier);
        }
    }

    /// Fresh network evidence on `connection`, at `at`.
    pub fn evidence(&mut self, connection: ConnectionId, at: MonoTime) {
        if let Some(s) = self.current(connection) {
            s.newest = Some(s.newest.map_or(at, |n| n.max(at)));
            s.lost_to_gap = false;
        }
    }

    /// The session on `connection` ended.
    pub fn session_ended(&mut self, connection: ConnectionId) {
        if self.current(connection).is_some() {
            self.session = None;
            self.ended = true;
        }
    }

    /// A gap was found: the lease is lost until fresh evidence renews it, and
    /// the unacknowledged gap fails the source on its own (§AR-networks.3).
    pub fn gap(&mut self) {
        if let Some(s) = self.session.as_mut() {
            s.lost_to_gap = true;
        }
    }

    /// Whether the lease is held at `now`.
    pub fn status(&self, now: MonoTime) -> LeaseStatus {
        let Some(s) = &self.session else {
            return LeaseStatus::NotHeld(if self.ended {
                CannotVouch::SessionEnded
            } else {
                CannotVouch::NoLease
            });
        };
        let (Some(frontier), Some(newest)) = (s.frontier, s.newest) else {
            return LeaseStatus::NotHeld(CannotVouch::NoLease);
        };
        if s.lost_to_gap {
            return LeaseStatus::NotHeld(CannotVouch::NoLease);
        }
        let age = now.0.saturating_sub(newest.0);
        if age > self.max_age.0 {
            // Rounded up, so the age said is always past the maximum (§FS-record.1.2.1).
            let seconds = age.as_secs() + u64::from(age.subsec_nanos() > 0);
            return LeaseStatus::NotHeld(CannotVouch::NoEvidence { seconds });
        }
        LeaseStatus::Held(frontier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C1: ConnectionId = ConnectionId(1);
    const C2: ConnectionId = ConnectionId(2);

    fn at(secs: u64) -> MonoTime {
        MonoTime(Duration::from_secs(secs))
    }

    fn frontier(c: ConnectionId) -> Frontier {
        Frontier {
            connection: c,
            position: "2026-12-05T10:00:00Z".parse().unwrap(),
        }
    }

    fn held_at_zero() -> Lease {
        let mut l = Lease::new(MaxLeaseAge::twice(Duration::from_secs(60)));
        l.connected(C1);
        l.frontier(frontier(C1));
        l.evidence(C1, at(0));
        l
    }

    #[test]
    fn granted_only_once_connected_caught_up_and_fresh() {
        let mut l = Lease::new(MaxLeaseAge::twice(Duration::from_secs(60)));
        assert_eq!(l.status(at(0)), LeaseStatus::NotHeld(CannotVouch::NoLease));
        l.connected(C1);
        l.evidence(C1, at(0));
        assert_eq!(l.status(at(0)), LeaseStatus::NotHeld(CannotVouch::NoLease));
        l.frontier(frontier(C1));
        assert_eq!(l.status(at(1)), LeaseStatus::Held(frontier(C1)));
    }

    #[test]
    fn lost_past_the_maximum_age() {
        // §FS-record.3.7's example: a 60 s exchange, so 120 s; cut at 0, fails at 121 s.
        let l = held_at_zero();
        assert!(matches!(l.status(at(90)), LeaseStatus::Held(_)));
        assert!(matches!(l.status(at(120)), LeaseStatus::Held(_)));
        assert_eq!(
            l.status(at(121)),
            LeaseStatus::NotHeld(CannotVouch::NoEvidence { seconds: 121 })
        );
    }

    #[test]
    fn the_age_said_is_rounded_up_past_the_maximum() {
        // §FS-record.1.2.1: 120.4 s past evidence, with a 120 s maximum, says 121s, never 120s.
        let l = held_at_zero();
        let now = MonoTime(Duration::from_millis(120_400));
        assert_eq!(
            l.status(now),
            LeaseStatus::NotHeld(CannotVouch::NoEvidence { seconds: 121 })
        );
    }

    #[test]
    fn renewed_only_by_the_receiving_connection() {
        let mut l = held_at_zero();
        l.evidence(C2, at(100));
        assert!(matches!(l.status(at(121)), LeaseStatus::NotHeld(_)));
        l.evidence(C1, at(100));
        assert!(matches!(l.status(at(121)), LeaseStatus::Held(_)));
    }

    #[test]
    fn a_new_connection_starts_over() {
        let mut l = held_at_zero();
        l.connected(C2);
        l.evidence(C2, at(1));
        assert_eq!(l.status(at(1)), LeaseStatus::NotHeld(CannotVouch::NoLease));
        l.frontier(frontier(C1));
        assert_eq!(l.status(at(1)), LeaseStatus::NotHeld(CannotVouch::NoLease));
    }

    #[test]
    fn lost_when_the_session_ends_or_a_gap_is_found() {
        let mut l = held_at_zero();
        l.session_ended(C1);
        assert_eq!(
            l.status(at(1)),
            LeaseStatus::NotHeld(CannotVouch::SessionEnded)
        );
        let mut g = held_at_zero();
        g.gap();
        assert_eq!(g.status(at(1)), LeaseStatus::NotHeld(CannotVouch::NoLease));
        g.evidence(C1, at(2));
        assert!(matches!(g.status(at(2)), LeaseStatus::Held(_)));
    }
}
