//! The generation: one counter per conversation, advanced in the same
//! transaction as the fact behind it, once per fact (§AR-ledger.5,
//! §FS-sending.4).
//!
//! It advances once per message the first time Akoe observes it, by its
//! native id, whether or not a reported unit holds it; once per operation
//! recorded `accepted` ([`crate::record`]); once per finding of `sent`, unless a
//! message correlated with the operation already advanced it
//! ([`crate::resolve`]); once per revision and per tombstone, whichever unit
//! holds the message; and once per merge, to one past the greater of the two.
//! Akoe's own message read back under the native id it assigned does not
//! advance it again, and read back before its outcome is recorded it is the
//! message's first observation, so the acceptance then advances nothing
//! (§AR-ledger.5.1): either way it counts once. The functions here run inside
//! the caller's transaction, which also writes the fact with the generation
//! they return. The rule is the ledger's (§AR-crates.1). akoe-store's
//! `record_revision`, `record_tombstone` and `merge` still advance the
//! generation themselves, by the same rule as [`revision_observed`],
//! [`tombstone_observed`] and [`merge_found`], and the daemon's read path
//! relies on that (§AR-crates.1.1).

use akoe_model::{ConversationKey, Generation, NativeId};

use crate::record::OperationRecord;

use crate::error::LedgerError;
use crate::store::LedgerTx;

fn advance<T: LedgerTx>(tx: &mut T, key: ConversationKey) -> Result<Generation, LedgerError> {
    let conversation = tx
        .conversation(key)?
        .ok_or_else(|| LedgerError::Inconsistent(format!("no conversation {key}")))?;
    let generation = conversation.generation.next();
    tx.set_generation(key, generation)?;
    Ok(generation)
}

/// A message observed in `key`'s conversation: the generation it advances to,
/// which its `observed` row records, or none where it advances nothing,
/// because Akoe saw it before or it is an operation's own message whose
/// acceptance or finding already advanced the conversation.
pub fn message_observed<T: LedgerTx>(
    tx: &mut T,
    key: ConversationKey,
    id: &NativeId,
) -> Result<Option<Generation>, LedgerError> {
    if tx.observed(id)?.is_some() {
        return Ok(None);
    }
    if let Some(op) = tx.operation_with_native_id(id)?
        && op.advanced_to.is_some()
    {
        return Ok(None);
    }
    advance(tx, key).map(Some)
}

/// An operation recorded `accepted`: the generation it advances its
/// conversation to, which the operation keeps, or none where its own message
/// was read back before the outcome and advanced it then (§AR-ledger.5.1).
pub fn operation_accepted<T: LedgerTx>(
    tx: &mut T,
    op: &OperationRecord,
) -> Result<Option<Generation>, LedgerError> {
    if own_message_counted(tx, op)? {
        return Ok(None);
    }
    advance(tx, op.conversation).map(Some)
}

/// A person's finding of `sent` on an `unknown` operation: the generation it
/// advances to, or none where a message correlated with the operation already
/// advanced it (§AR-ledger.5, §AR-ledger.6).
pub fn found_sent<T: LedgerTx>(
    tx: &mut T,
    op: &OperationRecord,
) -> Result<Option<Generation>, LedgerError> {
    if own_message_counted(tx, op)? {
        return Ok(None);
    }
    advance(tx, op.conversation).map(Some)
}

/// Whether the operation's own message, by the native id Akoe assigned or
/// the network returned, was observed and advanced the generation then.
fn own_message_counted<T: LedgerTx>(tx: &mut T, op: &OperationRecord) -> Result<bool, LedgerError> {
    for id in [&op.native_id, &op.network_id].into_iter().flatten() {
        if tx.observed(id)?.is_some_and(|row| row.generation.is_some()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A revision of a message in `key`'s conversation, whichever unit holds it
/// (§FS-record.6.4).
pub fn revision_observed<T: LedgerTx>(
    tx: &mut T,
    key: ConversationKey,
) -> Result<Generation, LedgerError> {
    advance(tx, key)
}

/// A tombstone of a message in `key`'s conversation, whichever unit holds it
/// (§FS-record.6.4).
pub fn tombstone_observed<T: LedgerTx>(
    tx: &mut T,
    key: ConversationKey,
) -> Result<Generation, LedgerError> {
    advance(tx, key)
}

/// A merge found between two conversations: their set goes to one past the
/// greater of the two generations, on the canonical, older conversation; the
/// caller records the `merge` row with it (§AR-store.2, §FS-names.1.4).
pub fn merge_found<T: LedgerTx>(
    tx: &mut T,
    a: ConversationKey,
    b: ConversationKey,
) -> Result<Generation, LedgerError> {
    let generation_of = |tx: &mut T, key: ConversationKey| -> Result<Generation, LedgerError> {
        Ok(tx
            .conversation(key)?
            .ok_or_else(|| LedgerError::Inconsistent(format!("no conversation {key}")))?
            .generation)
    };
    let merged = Generation::merged(generation_of(tx, a)?, generation_of(tx, b)?);
    tx.set_generation(a.min(b), merged)?;
    Ok(merged)
}
