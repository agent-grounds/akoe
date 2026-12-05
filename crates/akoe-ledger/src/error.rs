//! What can go wrong in the ledger other than a refusal, which is an answer
//! (§AR-ledger, §AR-rpc.3).
//!
//! A [`LedgerError`] is a store failure or a defect, answered `internal`. A
//! [`ResolveError`] is a person's `akoe resolve` that names no operation, or one
//! that has nothing to resolve (§AR-ledger.6).

use akoe_model::{Finding, OperationNumber, OperationState};

use crate::attempt::KillPoint;
use crate::store::StoreError;

/// A failure of the ledger itself (§AR-rpc.3 `internal`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LedgerError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The operation is not in the ledger.
    #[error("operation {0} is not in the ledger")]
    NoOperation(OperationNumber),
    /// The operation's state does not allow the step, which no correct
    /// actor asks for: the state rules are the model's (§AR-ledger.1).
    #[error("operation {number} is {state}, not {wanted}")]
    WrongState {
        /// The operation.
        number: OperationNumber,
        /// Its state.
        state: OperationState,
        /// The state the step needs.
        wanted: OperationState,
    },
    /// The store's rows contradict each other, such as a stale generation
    /// with no fact that advanced it.
    #[error("the ledger is inconsistent: {0}")]
    Inconsistent(String),
    /// A kill point was reached and the switch stopped the work there, as a
    /// `SIGKILL` would (§AR-testing.5).
    #[error("stopped at {}", .0.name())]
    Killed(KillPoint),
}

/// Why `akoe resolve` recorded nothing (§AR-ledger.6).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// The store failed.
    #[error(transparent)]
    Ledger(#[from] LedgerError),
    /// No such operation: `not-found` of an operation.
    #[error("operation {0} is not in the ledger")]
    NotFound(OperationNumber),
    /// Only an `unknown` operation takes a finding: `refused`.
    #[error("operation {number} is {state}; only an unknown operation is resolved")]
    NotUnknown {
        /// The operation.
        number: OperationNumber,
        /// Its state.
        state: OperationState,
    },
    /// A finding is recorded once; another finding is refused.
    #[error("operation {number} was already found {finding}")]
    AlreadyFound {
        /// The operation.
        number: OperationNumber,
        /// The finding it has.
        finding: Finding,
    },
}

impl From<StoreError> for ResolveError {
    fn from(e: StoreError) -> Self {
        ResolveError::Ledger(LedgerError::Store(e))
    }
}
