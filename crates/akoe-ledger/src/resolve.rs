//! Resolving an `unknown`: a person's `akoe resolve` records a finding beside
//! the outcome, which stays `unknown`, with the evidence Akoe showed
//! (§AR-ledger.6, §FS-sending.3).
//!
//! Either finding unblocks the conversation, on a stream every unit of it.
//! `sent` advances the generation, unless a message correlated with the
//! operation by its native id already advanced it; `not-sent` does not, and
//! frees the operation's generation and caller key. Akoe never resolves an
//! operation from evidence by itself.

use akoe_model::{Finding, OperationNumber, OperationState, Timestamp};

use crate::error::{LedgerError, ResolveError};
use crate::record::Resolution;
use crate::store::{LedgerStore, LedgerTx};

/// What resolving did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The finding, as recorded.
    pub resolution: Resolution,
    /// Whether this call recorded it, rather than finding it recorded.
    pub recorded_now: bool,
}

/// Records `finding` on the `unknown` operation `number`, by `by_uid`
/// (§AR-ledger.6). Asked again with the same finding, it answers the
/// recorded one.
pub fn resolve<S: LedgerStore>(
    store: &mut S,
    number: OperationNumber,
    finding: Finding,
    by_uid: u32,
    now: Timestamp,
) -> Result<Resolved, ResolveError> {
    let mut tx = store.begin()?;
    let mut op = tx
        .operation(number)?
        .ok_or(ResolveError::NotFound(number))?;
    if op.state != OperationState::Unknown {
        return Err(ResolveError::NotUnknown {
            number,
            state: op.state,
        });
    }
    if let Some(resolution) = &op.resolution {
        if resolution.finding != finding {
            return Err(ResolveError::AlreadyFound {
                number,
                finding: resolution.finding,
            });
        }
        return Ok(Resolved {
            resolution: resolution.clone(),
            recorded_now: false,
        });
    }
    let mut evidence = Vec::new();
    let mut advanced = false;
    for id in [&op.native_id, &op.network_id].into_iter().flatten() {
        if let Some(row) = tx.observed(id)? {
            advanced |= row.generation.is_some();
            if !evidence.contains(id) {
                evidence.push(id.clone());
            }
        }
    }
    if finding == Finding::Sent {
        if !advanced {
            let conversation = tx.conversation(op.conversation)?.ok_or_else(|| {
                LedgerError::Inconsistent(format!("operation {number} names no conversation"))
            })?;
            let generation = conversation.generation.next();
            tx.set_generation(conversation.key, generation)?;
            op.advanced_to = Some(generation);
        }
        if let Some(label) = op.label().map(str::to_owned) {
            tx.note_label(op.conversation, &label)?;
        }
    }
    let resolution = Resolution {
        finding,
        at: now,
        by_uid,
        evidence,
    };
    op.resolution = Some(resolution.clone());
    tx.update_operation(&op)?;
    tx.commit()?;
    tracing::info!(
        "op={number} conv={} resolved={finding}",
        op.conversation.get()
    );
    Ok(Resolved {
        resolution,
        recorded_now: true,
    })
}
