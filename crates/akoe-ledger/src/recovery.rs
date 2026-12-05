//! Recovery after a crash, in one transaction before `akoed` opens its
//! sockets: what was in flight is settled, and nothing is resubmitted
//! (§AR-ledger.4, §AR-overview.5).
//!
//! An operation still `attempting` becomes `unknown`, because its bytes may
//! have reached the network; one still `admitted` becomes `rejected`, "not
//! attempted", because its mark never committed. A pending follow-up of an
//! accepted operation stays pending.

use akoe_model::{OperationNumber, Timestamp};

use crate::error::LedgerError;
use crate::store::{LedgerStore, LedgerTx};

/// What recovery settled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recovered {
    /// Operations found `attempting`, now `unknown`.
    pub unknown: Vec<OperationNumber>,
    /// Operations found `admitted`, now `rejected` as never attempted.
    pub rejected: Vec<OperationNumber>,
}

/// Runs one account's recovery (§AR-ledger.4).
pub fn recover<S: LedgerStore>(store: &mut S, now: Timestamp) -> Result<Recovered, LedgerError> {
    let mut tx = store.begin()?;
    let mut recovered = Recovered::default();
    for mut op in tx.in_flight()? {
        let Some((state, note)) = op.state.recovered() else {
            continue;
        };
        match state {
            akoe_model::OperationState::Unknown => recovered.unknown.push(op.number),
            _ => recovered.rejected.push(op.number),
        }
        op.state = state;
        op.diagnosis = Some(note.to_owned());
        op.outcome_at = Some(now);
        tx.update_operation(&op)?;
    }
    tx.commit()?;
    recovered.unknown.sort();
    recovered.rejected.sort();
    Ok(recovered)
}
