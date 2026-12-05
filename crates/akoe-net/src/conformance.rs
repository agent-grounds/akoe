//! The conformance kit every adapter crate runs: one suite, parameterized by
//! an adapter and a scripted peer (§AR-testing.3). A stub: the checks are named
//! here, and a later change fills in the runner.
//!
//! Each check is one assertion of §AR-testing.3. An adapter crate runs the kit
//! from its own tests against its scripted peer (for mail, `akoe-testkit`'s
//! IMAP and SMTP servers, which log every command), and a check it cannot run,
//! such as `settle` on a network with no archive, must still hold as a refusal.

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

/// What a run of the kit found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The checks that held.
    pub passed: Vec<Check>,
    /// The checks that failed, with what was seen.
    pub failed: Vec<(Check, String)>,
}

impl Report {
    /// Whether every check that ran held.
    pub fn ok(&self) -> bool {
        self.failed.is_empty()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} passed, {} failed",
            self.passed.len(),
            self.failed.len()
        )?;
        for (check, seen) in &self.failed {
            write!(f, "\n  {check:?}: {seen}")?;
        }
        Ok(())
    }
}
