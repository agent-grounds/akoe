//! `retire` and `purge`: a person's act on one unit, a thread, an episode or
//! an exchange (§FS-record.4.1, §FS-record.4.2, §AR-store.5).
//!
//! The unit is named by its reported id, on the account the request names or
//! the one its row key's provider resolves to (§AR-rpc.2.2). A row key's
//! source must hold the unit: a stream unit reported under another scope is
//! not found there. A stream's own id names no one unit, so it is refused.
//! Retiring a retired unit records nothing more; one brought back by a change
//! since is retired again (§AR-store.2.1). Purge refuses what the store
//! refuses, naming the operation where one is the reason, and the answer
//! names the unit either way.

use akoe_model::ConversationId;
use akoe_rpc::answer_admin::UnitDone;
use akoe_rpc::request::{PurgeRequest, RetireRequest};
use akoe_rpc::{NotFoundOf, RpcError};
use akoe_store::{PurgeRefusal, StoreError, Tx, UnitRecord};

use super::{refused, store_failed};
use crate::actor::{AccountCtx, AccountHandle};
use crate::dispatch::UnitRef;
use crate::log::Line;
use crate::server::Ctx;

/// `retire` (§FS-record.4.1, §AR-rpc.2.2).
pub async fn retire(
    ctx: &Ctx,
    account: &AccountHandle,
    unit: UnitRef,
    _req: RetireRequest,
) -> Result<UnitDone, RpcError> {
    let uid = ctx.peer.uid;
    let reported = account.run(move |a| retire_on(a, &unit, uid)).await??;
    Ok(UnitDone {
        account: account.name().clone(),
        unit: reported,
    })
}

/// `purge` (§FS-record.4.2, §AR-store.5).
pub async fn purge(
    _ctx: &Ctx,
    account: &AccountHandle,
    unit: UnitRef,
    _req: PurgeRequest,
) -> Result<UnitDone, RpcError> {
    let reported = account.run(move |a| purge_on(a, &unit)).await??;
    Ok(UnitDone {
        account: account.name().clone(),
        unit: reported,
    })
}

fn retire_on(a: &mut AccountCtx, unit: &UnitRef, uid: u32) -> Result<ConversationId, RpcError> {
    let (name, now) = (a.name().clone(), a.now());
    let tx = a.store.begin().map_err(store_failed)?;
    let rec = find(&tx, unit)?;
    if !rec.retired {
        tx.retire_unit(rec.id, uid, now).map_err(store_failed)?;
        tx.commit().map_err(store_failed)?;
        Line::new("retired")
            .account(&name)
            .conv(rec.conversation)
            .info();
    }
    Ok(rec.reported)
}

fn purge_on(a: &mut AccountCtx, unit: &UnitRef) -> Result<ConversationId, RpcError> {
    let (name, now) = (a.name().clone(), a.now());
    let tx = a.store.begin().map_err(store_failed)?;
    let rec = find(&tx, unit)?;
    let purged = match tx.purge_unit(rec.id, now) {
        Ok(p) => p,
        Err(StoreError::PurgeRefused(why)) => return Err(purge_refused(why)),
        Err(e) => return Err(store_failed(e)),
    };
    tx.commit().map_err(store_failed)?;
    Line::new("purged")
        .account(&name)
        .conv(rec.conversation)
        .count("messages", u64::from(purged.messages))
        .count("operations", purged.operations.len() as u64)
        .info();
    // What went freed bytes inside pages still in use; only a rewrite frees them (§AR-store.5.1).
    a.store.compact().map_err(|e| {
        RpcError::internal(format!(
            "purged, but the store was not compacted, so its size has not fallen: {e}"
        ))
    })?;
    Ok(rec.reported)
}

/// The unit `unit` names, in the source its row key named if it named one.
fn find(tx: &Tx<'_>, unit: &UnitRef) -> Result<UnitRecord, RpcError> {
    let missing = || RpcError::not_found(NotFoundOf::Conversation, &unit.unit);
    let resolved = tx
        .resolve_reported(&unit.unit)
        .map_err(store_failed)?
        .ok_or_else(missing)?;
    let Some(id) = resolved.unit else {
        return Err(refused(format!(
            "{} is a whole stream; name one of its units, such as {}~1",
            unit.unit, unit.unit
        )));
    };
    let rec = tx.unit_known(id).map_err(store_failed)?;
    if let (Some(asked), Some(held)) = (&unit.scope, &rec.scope)
        && asked != held
    {
        return Err(missing());
    }
    Ok(rec)
}

/// A purge's refusal, naming the operation that is its reason.
fn purge_refused(why: PurgeRefusal) -> RpcError {
    let operation = match why {
        PurgeRefusal::NotRetired => None,
        PurgeRefusal::Unknown(n) | PurgeRefusal::InFlight(n) | PurgeRefusal::FollowUpPending(n) => {
            Some(n)
        }
    };
    refused(format!("purge: {why}; nothing deleted")).with_operation(operation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::OperationNumber;
    use akoe_rpc::ErrorCode;

    #[test]
    fn a_purge_refusal_names_its_operation() {
        let e = purge_refused(PurgeRefusal::FollowUpPending(OperationNumber(41)));
        assert_eq!(e.code, ErrorCode::Refused);
        assert_eq!(e.operation, Some(OperationNumber(41)));
        assert_eq!(
            e.message,
            "purge: operation 41 still owes a follow-up; nothing deleted"
        );
        let e = purge_refused(PurgeRefusal::NotRetired);
        assert_eq!(e.operation, None);
        assert_eq!(e.message, "purge: the unit is not retired; nothing deleted");
    }
}
