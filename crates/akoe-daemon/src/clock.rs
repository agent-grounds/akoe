//! The daemon's clocks: the wall clock every state is stamped with, and the
//! monotonic clock a keeper's lease is measured on (§AR-networks.3,
//! §FS-record.3.7).
//!
//! The ledger keeps no clock and is handed one ([`akoe_ledger::Clock`]); the
//! lease ages on [`mono_now`], which never jumps. A fake account inside
//! `akoed` reads the same function, so its evidence shares the actor's clock
//! (§AR-testing.4.1).

use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use akoe_model::Timestamp;
use akoe_net::lease::MonoTime;

/// Both clocks an account's actor reads.
pub trait DaemonClock: akoe_ledger::Clock {
    /// The monotonic clock, for leases and durations.
    fn mono(&self) -> MonoTime;
}

/// The system's clocks.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl akoe_ledger::Clock for SystemClock {
    fn now(&self) -> Timestamp {
        wall_now()
    }
}

impl DaemonClock for SystemClock {
    fn mono(&self) -> MonoTime {
        mono_now()
    }
}

/// The wall clock, at the system's precision.
pub fn wall_now() -> Timestamp {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i128);
    // A clock before 1970 or past year 9999 is a broken host; the epoch is not content.
    Timestamp::from_unix_nanos(nanos)
        .unwrap_or_else(|| Timestamp::from_unix_nanos(0).expect("the Unix epoch is a timestamp"))
}

/// The time since the process's first reading of this clock: monotonic, the
/// same for every actor and every fake account of the process.
pub fn mono_now() -> MonoTime {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    MonoTime(ORIGIN.get_or_init(Instant::now).elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_monotonic_clock_never_goes_back() {
        let a = mono_now();
        let b = mono_now();
        assert!(b >= a);
        assert!(wall_now().unix_nanos() > 0);
    }
}
