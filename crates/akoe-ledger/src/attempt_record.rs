//! What the record transaction writes for an attempt's answer
//! (§AR-ledger.3 step 3).
//!
//! The outcome and the network's own id; on `accepted`, the conversation's
//! generation advanced once, with the operation keeping the generation it
//! advanced to (§AR-ledger.5); on a chat network, Akoe's own message as an
//! `observed` row of the owner's under the id the network returned or Akoe
//! assigned, which the cutter gives its unit; on mail, the follow-ups the
//! operation owes and its label for the thread's room.

use akoe_model::{OperationNumber, OperationState, Timestamp};
use akoe_net::facts::WordsKept;
use akoe_net::send::{Attempt, FollowUpKind};

use crate::account::Account;
use crate::error::LedgerError;
use crate::record::OperationRecord;
use crate::store::{LedgerTx, OwnMessage};

/// Writes the outcome of `number`'s one attempt; the caller commits.
pub(super) fn write<T: LedgerTx>(
    tx: &mut T,
    account: &Account,
    number: OperationNumber,
    attempt: &Attempt,
    now: Timestamp,
) -> Result<OperationRecord, LedgerError> {
    let mut op = tx
        .operation(number)?
        .ok_or(LedgerError::NoOperation(number))?;
    let next = OperationState::from(attempt.outcome());
    if op.state != OperationState::Attempting || !op.state.can_become(next) {
        return Err(LedgerError::WrongState {
            number,
            state: op.state,
            wanted: OperationState::Attempting,
        });
    }
    op.state = next;
    op.outcome_at = Some(now);
    let mut owed = Vec::new();
    match attempt {
        Attempt::Accepted { network_id } => {
            op.network_id = network_id.clone();
            owed = accepted(tx, account, &mut op, now)?;
        }
        Attempt::Rejected { why } | Attempt::Unknown { why } => op.diagnosis = Some(why.clone()),
    }
    tx.update_operation(&op)?;
    // A follow-up is owed by an operation recorded `accepted`, so it follows the outcome.
    for kind in &owed {
        tx.insert_follow_up(op.number, kind)?;
    }
    Ok(op)
}

/// What acceptance writes beside the outcome, and the follow-ups it owes
/// (§AR-ledger.3, §AR-ledger.5).
fn accepted<T: LedgerTx>(
    tx: &mut T,
    account: &Account,
    op: &mut OperationRecord,
    now: Timestamp,
) -> Result<Vec<FollowUpKind>, LedgerError> {
    let conversation = tx.conversation(op.conversation)?.ok_or_else(|| {
        LedgerError::Inconsistent(format!("operation {} names no conversation", op.number))
    })?;
    let generation = conversation.generation.next();
    tx.set_generation(conversation.key, generation)?;
    op.advanced_to = Some(generation);
    if account.on_stream() {
        let native_id = op.network_id.clone().or_else(|| op.native_id.clone());
        if let Some(native_id) = native_id {
            let words = (account.facts.words != WordsKept::Nowhere)
                .then(|| op.words())
                .flatten();
            let unit = tx.record_own_message(&OwnMessage {
                conversation: conversation.key,
                native_id,
                author: account.from.clone(),
                sent_at: now,
                words,
                operation: op.number,
            })?;
            if op.is_stream_send(true) {
                op.unit = unit;
            }
        }
        return Ok(Vec::new());
    }
    let mut owed = Vec::new();
    if let Some(folder) = &account.filing.sent_folder {
        owed.push(FollowUpKind::SentFiling {
            folder: folder.clone(),
        });
    }
    if let Some(label) = op.label().map(str::to_owned) {
        if account.filing.server_labels {
            owed.push(FollowUpKind::Label {
                label: label.clone(),
            });
        }
        tx.note_label(conversation.key, &label)?;
    }
    Ok(owed)
}
