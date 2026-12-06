//! What an account's settings decide, for the parts that ask: whether a
//! project may send through it (§FS-sending.8), when a session's end is listed
//! (§FS-privacy.1), a keeper's maximum lease age (§FS-record.3.7), and the
//! timeout its blocks carry (§FS-interfaces.2.3).

use std::time::Duration;

use akoe_model::diagnosis::Refusal;
use akoe_model::{AttentionMode, Network, ProjectName, Room, Timestamp};

use crate::account::Account;

/// The `timeout_seconds` a block carries for `network`. A mail read lists and
/// fetches the scope's folders at each refresh, so it gets the 60 seconds the
/// specs' mail block shows (§FS-loop.1); a history reader likewise; a keeper
/// answers from its record, so ephor's own default of 30 serves it.
pub fn network_timeout_seconds(network: Network) -> u32 {
    match network {
        Network::Mail | Network::Slack | Network::Discord | Network::Matrix => 60,
        Network::WhatsApp | Network::Signal => 30,
    }
}

impl Account {
    /// Refuses `--as <project>` when the project is not among the account's
    /// senders. Provenance, not authentication: confinement is what stops an
    /// agent (§FS-sending.8). It does not apply to `akoe-forge reply`.
    pub fn check_sender(&self, project: &ProjectName) -> Result<(), Refusal> {
        if self.senders.contains(project) {
            Ok(())
        } else {
            Err(Refusal::SenderNotAllowed(project.clone()))
        }
    }

    /// Whether `akoe:attention` lists a session or grant that ends at `ends`,
    /// at `now`: once the end is within the declared warning period, and in any
    /// case once it has passed. Never guessed from the account's age
    /// (§FS-privacy.1).
    pub fn expiry_listed(&self, ends: Timestamp, now: Timestamp) -> bool {
        let warning =
            Duration::from_secs(u64::from(self.expiry_warning_days.unwrap_or(0)) * 86_400);
        now.plus(warning) >= ends
    }

    /// The keeper's maximum lease age: the account's own, or twice the
    /// interval of the keeper's harmless exchange with the network
    /// (§FS-record.3.7).
    pub fn max_lease_age(&self, exchange: Duration) -> Duration {
        self.max_lease_age_seconds
            .map_or(exchange * 2, |s| Duration::from_secs(u64::from(s)))
    }

    /// The quiet that closes an episode, where the account sets one; the
    /// cutter's twelve hours otherwise (§FS-names.1.5.1).
    pub fn quiet(&self) -> Option<Duration> {
        self.quiet_hours
            .map(|h| Duration::from_secs(u64::from(h) * 3_600))
    }

    /// The `timeout_seconds` this account's blocks carry (§FS-interfaces.2.3).
    pub fn block_timeout_seconds(&self) -> u32 {
        self.timeout_seconds
            .unwrap_or_else(|| network_timeout_seconds(self.network))
    }

    /// The mode `room` is read in: the one chosen, or `all` (§FS-record.7.1).
    pub fn mode_of(&self, room: &Room) -> AttentionMode {
        self.attention
            .iter()
            .find(|r| &r.room == room)
            .map_or(AttentionMode::All, |r| r.mode)
    }
}
