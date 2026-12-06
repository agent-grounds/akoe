//! The kill switch: built with the `fault-injection` feature, `akoed` reads
//! `AKOE_KILL_AT=<point>` and kills itself with `SIGKILL` when it reaches that
//! point, so a test restarts it and asserts the recovered state
//! (§AR-testing.5, §AR-ledger.4, §FS-record.3.5).
//!
//! The points are the ledger's four ([`KillPoint`]) and the daemon's own two
//! ([`DaemonPoint`]). Without the feature the switch never fires and the
//! variable is not read: a release build does not contain it.

use std::ops::ControlFlow;

use akoe_ledger::{KillPoint, KillSwitch};

/// The environment variable naming the point to die at.
pub const KILL_ENV: &str = "AKOE_KILL_AT";

/// The daemon's own kill points (§AR-testing.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DaemonPoint {
    /// A keeper's event was received and not yet committed.
    AfterReceiveBeforeCommit,
    /// A read of the network is under way; nothing of it is committed.
    MidObserve,
}

impl DaemonPoint {
    /// Every daemon point.
    pub const ALL: [DaemonPoint; 2] = [
        DaemonPoint::AfterReceiveBeforeCommit,
        DaemonPoint::MidObserve,
    ];

    /// Its name in `AKOE_KILL_AT`.
    pub fn name(self) -> &'static str {
        match self {
            DaemonPoint::AfterReceiveBeforeCommit => "after-receive-before-commit",
            DaemonPoint::MidObserve => "mid-observe",
        }
    }
}

/// Where the switch is set to fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KillAt {
    /// One of the attempt's points.
    Ledger(KillPoint),
    /// One of the daemon's.
    Daemon(DaemonPoint),
}

impl KillAt {
    /// The point `name` spells, of the six of §AR-testing.5.
    pub fn from_name(name: &str) -> Option<Self> {
        KillPoint::from_name(name).map(KillAt::Ledger).or_else(|| {
            DaemonPoint::ALL
                .into_iter()
                .find(|p| p.name() == name)
                .map(KillAt::Daemon)
        })
    }

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            KillAt::Ledger(p) => p.name(),
            KillAt::Daemon(p) => p.name(),
        }
    }
}

/// The switch every actor holds; a copy fires the same way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kill {
    at: Option<KillAt>,
}

impl Kill {
    /// A switch that never fires.
    pub fn never() -> Self {
        Self::default()
    }

    /// The switch `AKOE_KILL_AT` sets in a fault-injecting build; a name that
    /// is no point is refused, so a test's typo does not pass silently.
    #[cfg(feature = "fault-injection")]
    pub fn from_env() -> Result<Self, String> {
        match std::env::var(KILL_ENV) {
            Ok(name) if !name.is_empty() => KillAt::from_name(&name)
                .map(|at| Self { at: Some(at) })
                .ok_or_else(|| format!("{KILL_ENV}: no kill point is named {name:?}")),
            _ => Ok(Self::never()),
        }
    }

    /// Without fault injection the variable is not read.
    #[cfg(not(feature = "fault-injection"))]
    pub fn from_env() -> Result<Self, String> {
        Ok(Self::never())
    }

    /// The point the switch is set at, if any.
    pub fn at(&self) -> Option<KillAt> {
        self.at
    }

    /// The daemon reached `point`: dies there if the switch is set to it.
    pub fn reached_daemon(&self, point: DaemonPoint) {
        if self.at == Some(KillAt::Daemon(point)) {
            die(point.name());
        }
    }
}

impl KillSwitch for Kill {
    fn reached(&mut self, at: KillPoint) -> ControlFlow<()> {
        if self.at == Some(KillAt::Ledger(at)) {
            die(at.name());
        }
        ControlFlow::Continue(())
    }
}

/// Dies as a `SIGKILL` would: no destructor runs and nothing uncommitted is
/// written (§AR-testing.5).
#[cfg(feature = "fault-injection")]
fn die(point: &'static str) -> ! {
    crate::log::Line::new("kill point reached")
        .outcome(point)
        .warn();
    let pid = std::process::id().to_string();
    let _ = std::process::Command::new("kill")
        .args(["-KILL", &pid])
        .status();
    // Where no `kill` could be run, abort is the nearest.
    std::process::abort()
}

#[cfg(not(feature = "fault-injection"))]
fn die(_point: &'static str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_points_have_their_names() {
        // §AR-testing.5 names the six points AKOE_KILL_AT takes.
        let names = [
            "after-admit",
            "after-mark",
            "after-submit",
            "before-outcome-commit",
            "after-receive-before-commit",
            "mid-observe",
        ];
        for name in names {
            assert_eq!(KillAt::from_name(name).map(KillAt::name), Some(name));
        }
        assert_eq!(KillAt::from_name("after-lunch"), None);
    }

    #[test]
    fn a_switch_set_nowhere_lets_every_point_pass() {
        let mut k = Kill::never();
        for p in KillPoint::ALL {
            assert_eq!(k.reached(p), ControlFlow::Continue(()));
        }
        k.reached_daemon(DaemonPoint::MidObserve);
    }
}
