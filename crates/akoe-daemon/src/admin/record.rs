//! The person's findings and acknowledgements on one account's record:
//! `resolve` (§AR-ledger.6, §FS-sending.3), `ack-gap` (§FS-record.3.4),
//! `reset-identity` (§FS-names.4.3) and `release-restore` (§FS-record.2.3).
//!
//! Each runs on the account's actor in one transaction and records the
//! caller's uid where the record keeps one. A finding is the ledger's to
//! record, with the evidence Akoe showed; the same finding again is done and
//! another is refused (§AR-ledger.6.1). An acknowledgement records the gap's
//! interval for good and vouches for nothing now. A release ends a restore's
//! hold on new sends; releasing a released account records nothing more.

use akoe_ledger::ResolveError;
use akoe_model::{Finding, IdentityEpoch};
use akoe_rpc::answer_admin::ResetIdentityAnswer;
use akoe_rpc::request::{
    AckGapRequest, ReleaseRestoreRequest, ResetIdentityRequest, ResolveRequest,
};
use akoe_rpc::views::Done;
use akoe_rpc::{NotFoundOf, RpcError};

use super::{refused, store_failed};
use crate::actor::{AccountCtx, AccountHandle};
use crate::log::Line;
use crate::server::Ctx;

/// `resolve`: a person's finding on an `unknown` (§AR-ledger.6).
pub async fn resolve(
    ctx: &Ctx,
    account: &AccountHandle,
    req: ResolveRequest,
) -> Result<Done, RpcError> {
    let uid = ctx.peer.uid;
    account.run(move |a| resolve_on(a, &req, uid)).await?
}

fn resolve_on(a: &mut AccountCtx, req: &ResolveRequest, uid: u32) -> Result<Done, RpcError> {
    let (name, now) = (a.name().clone(), a.now());
    match akoe_ledger::resolve(&mut a.ledger(None), req.operation, req.finding, uid, now) {
        Ok(r) => {
            if r.recorded_now {
                Line::new("resolved")
                    .account(&name)
                    .op(req.operation)
                    .outcome(match req.finding {
                        Finding::Sent => "sent",
                        Finding::NotSent => "not-sent",
                    })
                    .info();
            }
            Ok(Done {})
        }
        Err(ResolveError::NotFound(n)) => Err(RpcError::not_found(NotFoundOf::Operation, n)),
        Err(e @ ResolveError::NotUnknown { number, .. })
        | Err(e @ ResolveError::AlreadyFound { number, .. }) => {
            Err(refused(e.to_string()).with_operation(Some(number)))
        }
        Err(ResolveError::Ledger(e)) => Err(RpcError::internal(e.to_string())),
    }
}

/// `ack-gap`: records a gap's interval as acknowledged, for good, with the
/// period its receipt is listed for (§FS-record.3.4, §AR-rpc.2.5).
pub async fn ack_gap(
    ctx: &Ctx,
    account: &AccountHandle,
    req: AckGapRequest,
) -> Result<Done, RpcError> {
    let uid = ctx.peer.uid;
    account.run(move |a| ack_gap_on(a, &req, uid)).await?
}

/// The longest period a receipt is listed for, ten years (§AR-rpc.2.5).
const MAX_RECEIPT_DAYS: u32 = 3650;

fn ack_gap_on(a: &mut AccountCtx, req: &AckGapRequest, uid: u32) -> Result<Done, RpcError> {
    if req.receipt_days.is_some_and(|d| d > MAX_RECEIPT_DAYS) {
        return Err(refused(format!(
            "a receipt is listed for at most {MAX_RECEIPT_DAYS} days; nothing acknowledged"
        )));
    }
    let (name, now) = (a.name().clone(), a.now());
    let tx = a.store.begin().map_err(store_failed)?;
    let gap = tx.gap(req.gap).map_err(store_failed)?.ok_or_else(|| {
        refused(format!(
            "no gap {} on this account; nothing acknowledged",
            req.gap.0
        ))
    })?;
    if let Some((_, at)) = gap.acknowledged {
        return Err(refused(format!(
            "gap {} was acknowledged at {at}; nothing changed",
            req.gap.0
        )));
    }
    tx.ack_gap(req.gap, uid, now, req.receipt_days)
        .map_err(store_failed)?;
    tx.commit().map_err(store_failed)?;
    Line::new("gap acknowledged")
        .account(&name)
        .count("gap", req.gap.0)
        .count("receipt_days", req.receipt_days.map_or(0, u64::from))
        .info();
    Ok(Done {})
}

/// `reset-identity`: moves the account's identity epoch, which gives every
/// issued id a new spelling and keeps the ledger (§FS-names.4.3).
pub async fn reset_identity(
    _ctx: &Ctx,
    account: &AccountHandle,
    _req: ResetIdentityRequest,
) -> Result<ResetIdentityAnswer, RpcError> {
    let epoch = account.run(reset_on).await??;
    Ok(ResetIdentityAnswer {
        account: account.name().clone(),
        epoch,
    })
}

fn reset_on(a: &mut AccountCtx) -> Result<IdentityEpoch, RpcError> {
    let name = a.name().clone();
    let tx = a.store.begin().map_err(store_failed)?;
    let epoch = tx.reset_identity().map_err(store_failed)?;
    tx.commit().map_err(store_failed)?;
    Line::new("identity reset")
        .account(&name)
        .count("epoch", u64::from(epoch.get()))
        .info();
    Ok(epoch)
}

/// `release-restore`: a person's word that what went out since the copy was
/// checked, which lets the account admit new sends again (§FS-record.2.3,
/// §AR-store.5).
pub async fn release_restore(
    _ctx: &Ctx,
    account: &AccountHandle,
    _req: ReleaseRestoreRequest,
) -> Result<Done, RpcError> {
    account.run(release_on).await?
}

fn release_on(a: &mut AccountCtx) -> Result<Done, RpcError> {
    let (name, now) = (a.name().clone(), a.now());
    let tx = a.store.begin().map_err(store_failed)?;
    if tx.release_restore(now).map_err(store_failed)? {
        tx.commit().map_err(store_failed)?;
        Line::new("restore released").account(&name).info();
        return Ok(Done {});
    }
    match tx.account().map_err(store_failed)?.restore {
        Some(_) => Ok(Done {}),
        None => Err(refused(
            "this account was not restored from a copy; nothing to release",
        )),
    }
}
