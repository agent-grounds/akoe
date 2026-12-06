//! Recording an observed message with the generation the ledger's rule gives
//! it, in one transaction (§AR-ledger.5, §AR-overview.4.1).
//!
//! The rule is `akoe_ledger::generation`'s alone; the store writes the row
//! with what the rule returned and decides nothing (§AR-crates.1). So Akoe's
//! own message read back before its outcome is recorded advances the
//! generation once, here, and its acceptance then advances nothing; read back
//! after the acceptance it advances nothing here (§AR-ledger.5.1).

use akoe_ledger::{LedgerError, generation};
use akoe_model::ConversationKey;
use akoe_store::{NewMessage, Recorded, UnitId};

use super::{LedgerDbTx, rows};

/// Records `m` in `key`'s conversation, in `unit` where the cutter gave it
/// one, advancing the generation as the ledger's rule says; the caller
/// commits.
pub fn message(
    tx: &mut LedgerDbTx<'_>,
    key: ConversationKey,
    unit: Option<UnitId>,
    m: &NewMessage<'_>,
) -> Result<Recorded, LedgerError> {
    let advanced = generation::message_observed(tx, key, &m.message.native_id)?;
    let recorded = tx
        .store()
        .record_message(key, unit, m, advanced)
        .map_err(rows::fail)?;
    Ok(recorded)
}
