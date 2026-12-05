//! What a stale refusal names: the first fact after the request's generation,
//! whichever unit it is in (§AR-ledger.2 step 5, §FS-sending.5.3).
//!
//! Each fact records the generation it advanced its conversation to, so the
//! first one above the draft's generation is what moved the conversation past
//! it. A deletion is named by its author, time and unit and the deletion text,
//! never by the deleted words. On mail, whose words the store does not keep, a
//! message is named by author and time, and the actor may read its words after
//! the transaction (§AR-store.4).

use akoe_model::diagnosis::StaleCause;
use akoe_model::message::MESSAGE_DELETED;
use akoe_model::{Generation, NativeId};

use crate::error::LedgerError;
use crate::store::{ConversationRow, GenerationFact, LedgerTx};

/// The cause of a stale refusal, and the message whose words the actor may
/// still read.
pub(crate) fn cause<T: LedgerTx>(
    tx: &mut T,
    conversation: &ConversationRow,
    after: Generation,
) -> Result<(StaleCause, Option<NativeId>), LedgerError> {
    let fact = tx
        .first_fact_after(conversation.key, after)?
        .ok_or_else(|| {
            LedgerError::Inconsistent(format!(
                "conversation {} is at generation {} and no fact advanced it past {after}",
                conversation.key, conversation.generation
            ))
        })?;
    Ok(match fact {
        GenerationFact::Message {
            native_id,
            author,
            unit,
            at,
            words,
        } => {
            let read = words.is_none().then_some(native_id);
            (
                StaleCause::Message {
                    author,
                    unit,
                    at,
                    words,
                },
                read,
            )
        }
        GenerationFact::Revision {
            author,
            unit,
            at,
            words,
        } => (
            StaleCause::Revision {
                author,
                unit,
                at,
                words,
            },
            None,
        ),
        GenerationFact::Tombstone {
            author,
            unit,
            at,
            deletion_text,
        } => (
            StaleCause::Tombstone {
                author,
                unit,
                at,
                shown: deletion_text.unwrap_or_else(|| MESSAGE_DELETED.to_owned()),
            },
            None,
        ),
        GenerationFact::Accepted(operation) => {
            let words = tx.operation(operation)?.and_then(|op| op.words());
            (StaleCause::Accepted { operation, words }, None)
        }
        GenerationFact::FoundSent(operation) => (StaleCause::FoundSent { operation }, None),
        GenerationFact::Merge { other, found_at } => (StaleCause::Merge { other, found_at }, None),
    })
}
