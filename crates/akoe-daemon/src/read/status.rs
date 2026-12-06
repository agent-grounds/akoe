//! `status`: per account, whether it vouches and why not, its gaps, its
//! record against its quota, its `unknown` operations with no finding, and a
//! restore no person has released (§AR-rpc.2).
//!
//! Each account answers from its own actor, in the configuration's order. A
//! keeper vouches while it holds its lease and no gap is unacknowledged
//! (§AR-networks.3); a reader vouches only by a read that completes during a
//! request (§AR-networks.4), so here it is said to vouch where it has its
//! adapter, and the next read decides. An account whose store did not open
//! does not vouch, and says why, and one out for its restart does not vouch,
//! restarting. Each account is reached at its own visit, so a slow one holds
//! no other (§AR-overview.5.1).

use akoe_net::lease::LeaseStatus;
use akoe_rpc::RpcError;
use akoe_rpc::answer_read::{AccountStatus, StatusAnswer};
use akoe_rpc::request::StatusRequest;
use akoe_rpc::views::GapView;

use crate::actor::AccountCtx;
use crate::daemon::{RESTARTING, Seat};
use crate::server::Ctx;

/// `status` (§AR-rpc.2).
pub async fn status(ctx: &Ctx, _req: StatusRequest) -> Result<StatusAnswer, RpcError> {
    let mut accounts = Vec::new();
    for name in ctx.daemon.names() {
        let Some(seat) = ctx.daemon.seat(&name) else {
            continue;
        };
        accounts.push(match seat {
            Seat::Open(account) => account.run(account_status).await??,
            Seat::Unopened(u) => closed_status(&u.account, &u.why),
            Seat::Out(account) => closed_status(&account, RESTARTING),
        });
    }
    Ok(StatusAnswer { accounts })
}

/// An account whose store is not open, as it did not open or the account is
/// out for its restart: it does not vouch, saying `why`, and its record
/// cannot be read (§AR-overview.5.1).
fn closed_status(account: &akoe_config::Account, why: &str) -> AccountStatus {
    AccountStatus {
        account: account.name.clone(),
        network: account.network,
        vouches: false,
        why_not: Some(why.to_owned()),
        gaps: Vec::new(),
        record_bytes: 0,
        quota_bytes: account.quota.map_or(0, |q| q.bytes),
        unknown_operations: Vec::new(),
        restored_from: None,
    }
}

fn account_status(ctx: &mut AccountCtx) -> Result<AccountStatus, RpcError> {
    let failed = |e: akoe_store::StoreError| RpcError::internal(format!("store: {e}"));
    let (gaps, unknown, restore, bytes) = {
        let tx = ctx.store.read().map_err(failed)?;
        let gaps = tx.gaps().map_err(failed)?;
        let unknown = tx.unresolved_operations().map_err(failed)?;
        let restore = tx.restore_hold().map_err(failed)?;
        (gaps, unknown, restore, tx.record_bytes().map_err(failed)?)
    };
    let unacknowledged = gaps.iter().any(|g| g.acknowledged.is_none());
    let (vouches, why_not) = match ctx.lease_status() {
        Some(LeaseStatus::Held(_)) if unacknowledged => {
            (false, Some("an unacknowledged gap".to_owned()))
        }
        Some(LeaseStatus::Held(_)) => (true, None),
        Some(LeaseStatus::NotHeld(why)) => (false, Some(why.to_string())),
        None => (ctx.missing.is_none(), ctx.missing.clone()),
    };
    Ok(AccountStatus {
        account: ctx.name().clone(),
        network: ctx.network(),
        vouches,
        why_not,
        gaps: gaps
            .into_iter()
            .map(|g| GapView {
                id: g.id,
                interval: g.interval,
                acknowledged: g.acknowledged.is_some(),
                receipt_until: g.receipt_until,
            })
            .collect(),
        record_bytes: bytes,
        quota_bytes: ctx.config.quota.map_or(0, |q| q.bytes),
        unknown_operations: unknown.into_iter().map(|op| op.number).collect(),
        restored_from: restore.map(|r| r.copy),
    })
}
