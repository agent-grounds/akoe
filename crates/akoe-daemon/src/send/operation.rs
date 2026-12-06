//! `operation`: an operation's recorded outcome, its `--as` project, a
//! person's finding and the evidence beside it, by number or by caller key
//! (§FS-interfaces.4.3, §AR-ledger.1).
//!
//! The newest operation with a key is the one shown, with the messages a read
//! correlated with it by native id as its evidence, which resolves nothing
//! (§FS-sending.3). An operation still
//! admitted or attempting has no outcome yet (§FS-interfaces.4.3.1). On a
//! restored account no person has released, a number or key the restored
//! ledger lacks is answered held, naming the copy, never `not-found`: it may
//! name an operation admitted after the copy (§FS-record.2.3).

use akoe_model::{AccountName, CalendarDate, ConversationId, NativeId, Outcome};
use akoe_rpc::answer_read::{FindingView, OperationAnswer, OperationView, RestoreHold};
use akoe_rpc::request::{OperationRef, OperationRequest};
use akoe_rpc::{NotFoundOf, RpcError};
use akoe_store::{OperationRecord, Tx};

use crate::actor::AccountCtx;

/// Reads the operation `req` names, on the actor.
pub(crate) fn read(
    ctx: &mut AccountCtx,
    req: &OperationRequest,
) -> Result<OperationAnswer, RpcError> {
    let account = ctx.name().clone();
    let store =
        |e: akoe_store::StoreError| RpcError::internal(format!("the store cannot be read: {e}"));
    let tx = ctx.store.read().map_err(store)?;
    let found = match &req.which {
        OperationRef::Number(n) => tx.operation(*n),
        OperationRef::Key(k) => tx.operation_by_key(k),
    }
    .map_err(store)?;
    if let Some(op) = found {
        return view(&tx, &op)
            .map(|v| OperationAnswer::Recorded(Box::new(v)))
            .map_err(store);
    }
    if let Some(hold) = tx.restore_hold().map_err(store)?.filter(|h| h.holds()) {
        return Ok(OperationAnswer::Held(held(&account, hold.copy)));
    }
    Err(match &req.which {
        OperationRef::Number(n) => RpcError::not_found(NotFoundOf::Operation, n),
        OperationRef::Key(k) => RpcError::not_found(NotFoundOf::Operation, k),
    })
}

/// A number or key the restored ledger lacks: `unknown`, naming the copy.
fn held(account: &AccountName, copy: CalendarDate) -> RestoreHold {
    RestoreHold {
        operation: None,
        outcome: Outcome::Unknown,
        note: format!(
            "restored from a copy of {copy}; this operation may have been admitted after the \
             copy; check what was sent since and run akoe release-restore {account}"
        ),
        copy,
    }
}

/// The messages a read correlated with `op`: the native id it was rendered
/// with, and the network's, where a read observed them (§FS-sending.3).
fn evidence(tx: &Tx<'_>, op: &OperationRecord) -> akoe_store::Result<Vec<NativeId>> {
    let mut shown = Vec::new();
    for id in [&op.native_id, &op.network_id].into_iter().flatten() {
        if tx.observed_native(id)?.is_some() && !shown.contains(id) {
            shown.push(id.clone());
        }
    }
    Ok(shown)
}

/// The view of `op`: the conversation it went into is a chat send's unit once
/// it joined one, else the conversation's reported id (§FS-sending.7).
fn view(tx: &Tx<'_>, op: &OperationRecord) -> akoe_store::Result<OperationView> {
    let unit = match (op.unit, op.generation) {
        (Some(u), None) => tx.unit_key(u)?,
        _ => None,
    };
    let conversation = match unit {
        Some(u) => ConversationId::from(u),
        None => tx.conversation_known(op.conversation)?.reported,
    };
    Ok(OperationView {
        number: op.number,
        kind: op.kind,
        state: op.state,
        outcome: op.outcome(),
        key: op.caller_key.clone(),
        as_project: op.project.clone(),
        conversation,
        finding: op.finding.as_ref().map(|f| FindingView {
            finding: f.finding,
            at: f.at,
            by_uid: f.by_uid,
        }),
        evidence: evidence(tx, op)?,
        admitted_at: op.admitted_at,
        attempted_at: op.attempting_at,
        outcome_at: op.outcome_at,
        native_id: op.native_id.clone(),
        network_id: op.network_id.clone(),
        note: op.diagnosis.clone(),
    })
}
