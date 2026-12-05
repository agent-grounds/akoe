//! The conformance kit every adapter crate runs: one suite, parameterized by
//! an adapter and a scripted peer (§AR-testing.3).
//!
//! Each [`Check`] is one assertion of §AR-testing.3. An adapter crate
//! implements [`ScriptedPeer`] over its peer (for mail, `akoe-testkit`'s IMAP
//! and SMTP servers, which log every command) and calls [`run`] from its own
//! tests. The adapter's facts say which checks apply: a sending check runs
//! where the account can send, the lease and acknowledgement checks where it
//! keeps a session, the edit and deletion parts where the network reports
//! them, the mention check where it has native mentions. A check that does
//! not apply is reported as skipped, with why, and never as passed; one whose
//! inability is itself the rule, as settle on a network with no archive,
//! passes as the refusal it must be.
//!
//! The kit plays the account's actor itself: it renders and attempts, reads
//! with a cache the peer supplies, and commits a keeper's events from an
//! [`EventInbox`](crate::sink::EventInbox), so what it proves is what the
//! actor will see.

mod leasing;
mod peer;
mod receive;
mod reception;
mod records;
mod rooms;
mod sending;
mod session;
mod settling;

pub use peer::{Scene, ScriptedPeer, SendFault, SendPlay};

use std::fmt;

/// One assertion of the conformance kit (§AR-testing.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Check {
    /// An `attempt` is one submission, under every scripted fault.
    OneSubmission,
    /// Each failure point is classified `rejected` or `unknown` as
    /// §AR-networks.2 says.
    Classification,
    /// Nothing a contact or another client could see is sent on reception.
    NoSideEffects,
    /// `commit` precedes the network's acknowledgement.
    CommitBeforeAck,
    /// A lease is granted only from the receiving session.
    LeaseFromSession,
    /// A mention of another member decodes as that member's id and selects
    /// nothing in the cutter.
    OtherMentionSelectsNothing,
    /// An edit keeps the first time and carries no marker; a deletion carries
    /// none of the deleted words; times keep full precision.
    EditsAndPrecision,
    /// Rooms are spelled byte-identically from two accounts, threads take
    /// their parent's room, and an unknown parent is reported without one.
    Rooms,
    /// Settle moves the thread on a connection of its own, repeats as `{}`,
    /// and changes nothing Akoe reports; other networks refuse it.
    Settle,
}

impl Check {
    /// Every check, in the order §AR-testing.3 lists them.
    pub const ALL: [Check; 9] = [
        Check::OneSubmission,
        Check::Classification,
        Check::NoSideEffects,
        Check::CommitBeforeAck,
        Check::LeaseFromSession,
        Check::OtherMentionSelectsNothing,
        Check::EditsAndPrecision,
        Check::Rooms,
        Check::Settle,
    ];
}

/// What one check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It held.
    Passed,
    /// It failed, with what was seen.
    Failed(String),
    /// It does not apply to this adapter, with why.
    Skipped(String),
}

impl Verdict {
    /// Passed, or failed with every problem found, joined by `; `.
    pub(crate) fn from_problems(problems: Vec<String>) -> Self {
        if problems.is_empty() {
            Verdict::Passed
        } else {
            Verdict::Failed(problems.join("; "))
        }
    }
}

/// What a run of the kit found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The checks that held.
    pub passed: Vec<Check>,
    /// The checks that failed, with what was seen.
    pub failed: Vec<(Check, String)>,
    /// The checks that did not run, with why.
    pub skipped: Vec<(Check, String)>,
}

impl Report {
    /// Whether every check that ran held.
    pub fn ok(&self) -> bool {
        self.failed.is_empty()
    }

    /// Records one check's verdict.
    pub fn record(&mut self, check: Check, verdict: Verdict) {
        match verdict {
            Verdict::Passed => self.passed.push(check),
            Verdict::Failed(seen) => self.failed.push((check, seen)),
            Verdict::Skipped(why) => self.skipped.push((check, why)),
        }
    }

    /// The verdict recorded for `check`, if it ran.
    pub fn verdict(&self, check: Check) -> Option<Verdict> {
        if self.passed.contains(&check) {
            return Some(Verdict::Passed);
        }
        let find = |list: &[(Check, String)]| {
            list.iter()
                .find(|(c, _)| *c == check)
                .map(|(_, s)| s.clone())
        };
        find(&self.failed)
            .map(Verdict::Failed)
            .or_else(|| find(&self.skipped).map(Verdict::Skipped))
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} passed, {} failed, {} skipped",
            self.passed.len(),
            self.failed.len(),
            self.skipped.len()
        )?;
        for (check, seen) in &self.failed {
            write!(f, "\n  failed {check:?}: {seen}")?;
        }
        for (check, why) in &self.skipped {
            write!(f, "\n  skipped {check:?}: {why}")?;
        }
        Ok(())
    }
}

/// Runs every check against the peer's adapter (§AR-testing.3).
pub async fn run<P: ScriptedPeer + ?Sized>(peer: &mut P) -> Report {
    run_checks(peer, &Check::ALL).await
}

/// Runs the named checks only, in the order §AR-testing.3 lists them.
pub async fn run_checks<P: ScriptedPeer + ?Sized>(peer: &mut P, checks: &[Check]) -> Report {
    let mut report = Report::default();
    let wanted = |c: Check| checks.contains(&c);
    if wanted(Check::OneSubmission) || wanted(Check::Classification) {
        let (one, classified) = sending::check(peer).await;
        if wanted(Check::OneSubmission) {
            report.record(Check::OneSubmission, one);
        }
        if wanted(Check::Classification) {
            report.record(Check::Classification, classified);
        }
    }
    if wanted(Check::NoSideEffects) {
        report.record(Check::NoSideEffects, reception::no_side_effects(peer).await);
    }
    if wanted(Check::CommitBeforeAck) {
        report.record(
            Check::CommitBeforeAck,
            reception::commit_before_ack(peer).await,
        );
    }
    if wanted(Check::LeaseFromSession) {
        report.record(Check::LeaseFromSession, leasing::check(peer).await);
    }
    if wanted(Check::OtherMentionSelectsNothing) {
        let verdict = records::other_mention(peer).await;
        report.record(Check::OtherMentionSelectsNothing, verdict);
    }
    if wanted(Check::EditsAndPrecision) {
        let verdict = records::edits_and_precision(peer).await;
        report.record(Check::EditsAndPrecision, verdict);
    }
    if wanted(Check::Rooms) {
        report.record(Check::Rooms, rooms::check(peer).await);
    }
    if wanted(Check::Settle) {
        report.record(Check::Settle, settling::check(peer).await);
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_what_failed_and_what_did_not_run() {
        let mut r = Report::default();
        r.record(Check::OneSubmission, Verdict::Passed);
        r.record(
            Check::Classification,
            Verdict::Failed("reset: rejected".into()),
        );
        r.record(Check::Settle, Verdict::Skipped("cannot settle".into()));
        assert!(!r.ok());
        assert_eq!(r.verdict(Check::OneSubmission), Some(Verdict::Passed));
        assert_eq!(r.verdict(Check::Rooms), None);
        assert_eq!(
            r.to_string(),
            "1 passed, 1 failed, 1 skipped\n  failed Classification: reset: rejected\n  \
             skipped Settle: cannot settle"
        );
    }

    #[test]
    fn every_fault_before_the_message_is_rejected_and_submits_nothing() {
        // §AR-networks.2's example: 550 at RCPT TO is rejected; a reset after `.` is unknown.
        assert_eq!(
            SendFault::Destination.outcome(),
            akoe_model::Outcome::Rejected
        );
        assert!(!SendFault::Destination.submits());
        assert_eq!(SendFault::Reset.outcome(), akoe_model::Outcome::Unknown);
        assert!(SendFault::Reset.submits());
        // §FS-sending.2's example: a 550 to the message data is rejected, though it arrived.
        assert_eq!(SendFault::Content.outcome(), akoe_model::Outcome::Rejected);
        assert_eq!(SendPlay::Fail(SendFault::Content).submissions(), 1);
        assert_eq!(SendPlay::all().count(), 8);
    }
}
