//! An operation's states and outcomes, and the rules that read only them
//! (§AR-ledger.1, §FS-sending.2).
//!
//! ```text
//! request ─admit─▶ admitted ─mark─▶ attempting ─▶ accepted | rejected | unknown
//!                     │ crash             │ crash
//!                     ▼                   ▼
//!                  rejected            unknown ──a person's resolve──▶ + finding
//! ```
//!
//! `accepted`, `rejected` and `unknown` are outcomes, each final; a finding is
//! added beside an `unknown`, never in place of it (§FS-sending.3).

use std::fmt;

use serde::{Deserialize, Serialize};

/// Whether an operation came through ephor's reply or `akoe send`
/// (§AR-ledger.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OperationKind {
    /// `akoe-forge reply`, a reply on a descriptor.
    Reply,
    /// `akoe send`, under a caller key.
    Send,
}

/// An operation's state (§AR-ledger.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OperationState {
    /// Admitted and written to the ledger; nothing sent.
    Admitted,
    /// Marked for its one attempt and committed; the adapter may be sending.
    Attempting,
    /// The network acknowledged that it accepted the message.
    Accepted,
    /// The network definitively refused it, or it never reached the network.
    Rejected,
    /// It may have reached the network, and no acknowledgement came.
    Unknown,
}

/// A final outcome (§FS-sending.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// Accepted by the network.
    Accepted,
    /// Definitively refused, or never attempted.
    Rejected,
    /// May have reached the network.
    Unknown,
}

/// A person's finding on an `unknown` operation (§FS-sending.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Finding {
    /// The person found it sent; the generation advances.
    Sent,
    /// The person found it not sent; its generation is free again.
    NotSent,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Finding::Sent => "sent",
            Finding::NotSent => "not-sent",
        })
    }
}

impl std::str::FromStr for Finding {
    type Err = crate::ParseError;
    fn from_str(s: &str) -> Result<Self, crate::ParseError> {
        match s {
            "sent" => Ok(Finding::Sent),
            "not-sent" => Ok(Finding::NotSent),
            _ => Err(crate::ParseError::new("finding", s, "not sent or not-sent")),
        }
    }
}

/// The diagnosis recovery records on an operation still `attempting`
/// (§AR-ledger.4).
pub const STOPPED_DURING_ATTEMPT: &str = "Akoe stopped during the attempt";
/// The diagnosis recovery records on an operation still `admitted`
/// (§AR-ledger.4).
pub const STOPPED_BEFORE_ATTEMPT: &str = "not attempted: Akoe stopped before the attempt";

/// What the lookup of admission does with an operation it found
/// (§AR-ledger.2, §FS-sending.5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupVerdict {
    /// Answer its acceptance, reconciled; send nothing.
    AnswerAccepted,
    /// Answer it as accepted, saying a person found it sent; send nothing.
    AnswerFoundSent,
    /// Answer `unknown`, naming it.
    AnswerUnknown,
    /// Wait for the attempt in flight and answer its outcome.
    JoinAttempt,
    /// Go on, as a new operation: a definite failure may be tried again.
    GoOn,
}

impl OperationState {
    /// The outcome, once the state is final.
    pub fn outcome(self) -> Option<Outcome> {
        match self {
            OperationState::Accepted => Some(Outcome::Accepted),
            OperationState::Rejected => Some(Outcome::Rejected),
            OperationState::Unknown => Some(Outcome::Unknown),
            OperationState::Admitted | OperationState::Attempting => None,
        }
    }

    /// Whether the ledger may move an operation from this state to `next`:
    /// admitted to attempting (the mark) or to rejected (recovery); attempting
    /// to any outcome. An outcome never changes (§AR-ledger.1).
    pub fn can_become(self, next: OperationState) -> bool {
        use OperationState::*;
        matches!(
            (self, next),
            (Admitted, Attempting)
                | (Admitted, Rejected)
                | (Attempting, Accepted)
                | (Attempting, Rejected)
                | (Attempting, Unknown)
        )
    }

    /// What recovery after a crash makes of this state, with its diagnosis:
    /// `attempting` becomes `unknown` and `admitted` becomes `rejected`
    /// (§AR-ledger.4). Final states stay.
    pub fn recovered(self) -> Option<(OperationState, &'static str)> {
        match self {
            OperationState::Attempting => Some((OperationState::Unknown, STOPPED_DURING_ATTEMPT)),
            OperationState::Admitted => Some((OperationState::Rejected, STOPPED_BEFORE_ATTEMPT)),
            _ => None,
        }
    }

    /// Whether it blocks every other operation on its conversation: one in
    /// flight, or an `unknown` no person has found (§FS-sending.5.2).
    pub fn blocks(self, finding: Option<Finding>) -> bool {
        match self {
            OperationState::Admitted | OperationState::Attempting => true,
            OperationState::Unknown => finding.is_none(),
            OperationState::Accepted | OperationState::Rejected => false,
        }
    }

    /// Whether it uses its generation, so another payload there is refused:
    /// all but a `rejected` one or an `unknown` found `not-sent`
    /// (§FS-sending.5.4).
    pub fn uses_generation(self, finding: Option<Finding>) -> bool {
        !(self == OperationState::Rejected || finding == Some(Finding::NotSent))
    }

    /// Whether `akoe:attention` lists it: `unknown` with no finding, whoever
    /// started it (§FS-interfaces.8).
    pub fn asks_for_a_person(self, finding: Option<Finding>) -> bool {
        self == OperationState::Unknown && finding.is_none()
    }

    /// What the lookup does with an operation of the same destination and
    /// identity (§AR-ledger.2 step 1).
    pub fn lookup(self, finding: Option<Finding>) -> LookupVerdict {
        match (self, finding) {
            (OperationState::Accepted, _) => LookupVerdict::AnswerAccepted,
            (OperationState::Unknown, Some(Finding::Sent)) => LookupVerdict::AnswerFoundSent,
            (OperationState::Unknown, None) => LookupVerdict::AnswerUnknown,
            (OperationState::Admitted | OperationState::Attempting, _) => {
                LookupVerdict::JoinAttempt
            }
            (OperationState::Rejected, _) | (OperationState::Unknown, Some(Finding::NotSent)) => {
                LookupVerdict::GoOn
            }
        }
    }
}

impl fmt::Display for OperationState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            OperationState::Admitted => "admitted",
            OperationState::Attempting => "attempting",
            OperationState::Accepted => "accepted",
            OperationState::Rejected => "rejected",
            OperationState::Unknown => "unknown",
        })
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Outcome::Accepted => "accepted",
            Outcome::Rejected => "rejected",
            Outcome::Unknown => "unknown",
        })
    }
}

impl From<Outcome> for OperationState {
    fn from(o: Outcome) -> Self {
        match o {
            Outcome::Accepted => OperationState::Accepted,
            Outcome::Rejected => OperationState::Rejected,
            Outcome::Unknown => OperationState::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::OperationState::*;
    use super::*;

    const ALL: [OperationState; 5] = [Admitted, Attempting, Accepted, Rejected, Unknown];

    #[test]
    fn an_outcome_never_changes() {
        for from in [Accepted, Rejected, Unknown] {
            for to in ALL {
                assert!(!from.can_become(to), "{from} -> {to}");
            }
        }
        assert!(Admitted.can_become(Attempting) && Admitted.can_become(Rejected));
        assert!(!Admitted.can_become(Accepted) && !Admitted.can_become(Unknown));
        for to in [Accepted, Rejected, Unknown] {
            assert!(Attempting.can_become(to));
        }
    }

    #[test]
    fn recovery_never_resubmits() {
        // §AR-ledger.4's example: killed between the mark and DATA, operation 12 is unknown.
        assert_eq!(
            Attempting.recovered(),
            Some((Unknown, STOPPED_DURING_ATTEMPT))
        );
        assert_eq!(
            Admitted.recovered(),
            Some((Rejected, STOPPED_BEFORE_ATTEMPT))
        );
        for s in [Accepted, Rejected, Unknown] {
            assert_eq!(s.recovered(), None);
        }
    }

    #[test]
    fn what_blocks_and_what_frees_a_generation() {
        assert!(Unknown.blocks(None) && Attempting.blocks(None) && Admitted.blocks(None));
        assert!(!Unknown.blocks(Some(Finding::Sent)) && !Unknown.blocks(Some(Finding::NotSent)));
        assert!(!Accepted.blocks(None) && !Rejected.blocks(None));
        assert!(!Rejected.uses_generation(None));
        assert!(!Unknown.uses_generation(Some(Finding::NotSent)));
        assert!(Unknown.uses_generation(Some(Finding::Sent)) && Accepted.uses_generation(None));
        assert!(Unknown.asks_for_a_person(None) && !Unknown.asks_for_a_person(Some(Finding::Sent)));
    }

    #[test]
    fn the_lookup_answers_as_recorded() {
        // §FS-sending.5.1: what is recorded is answered; a definite failure goes on.
        assert_eq!(Accepted.lookup(None), LookupVerdict::AnswerAccepted);
        assert_eq!(
            Unknown.lookup(Some(Finding::Sent)),
            LookupVerdict::AnswerFoundSent
        );
        assert_eq!(Unknown.lookup(None), LookupVerdict::AnswerUnknown);
        assert_eq!(Attempting.lookup(None), LookupVerdict::JoinAttempt);
        assert_eq!(Admitted.lookup(None), LookupVerdict::JoinAttempt);
        assert_eq!(Rejected.lookup(None), LookupVerdict::GoOn);
        assert_eq!(Unknown.lookup(Some(Finding::NotSent)), LookupVerdict::GoOn);
    }

    #[test]
    fn words_on_the_wire() {
        assert_eq!(
            serde_json::to_string(&Finding::NotSent).unwrap(),
            "\"not-sent\""
        );
        assert_eq!("not-sent".parse::<Finding>().unwrap(), Finding::NotSent);
        assert_eq!(
            serde_json::to_string(&Attempting).unwrap(),
            "\"attempting\""
        );
        assert_eq!(
            serde_json::to_string(&OperationKind::Reply).unwrap(),
            "\"reply\""
        );
        assert_eq!(OperationState::from(Outcome::Unknown), Unknown);
        assert_eq!(Unknown.outcome(), Some(Outcome::Unknown));
        assert_eq!(Attempting.outcome(), None);
    }
}
