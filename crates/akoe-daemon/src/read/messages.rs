//! `messages` on the account's actor: vouch first, write what was observed,
//! then answer from the store and, for mail, the bodies just read
//! (§AR-overview.4.1, §AR-forge.2, §AR-rpc.2.1).
//!
//! A reader vouches by a read that completes now; a keeper by its lease and
//! no unacknowledged gap (§AR-networks.3). A full record quota fails the source
//! as a whole (§FS-record.4.3). The answer holds every unit the requested
//! scope holds that is not retired and has a member (§FS-record.4.1); a mail
//! thread of which this read found nothing on the server is left out, and its
//! record stays (§FS-record.6.3). A unit carries a live descriptor only where
//! the account can send and its `replies` setting is on (§AR-forge.4).

use std::collections::BTreeMap;

use akoe_model::diagnosis::CannotVouch;
use akoe_model::scope::NetworkScope;
use akoe_model::{ConversationKey, Scope};
use akoe_net::lease::{LeaseStatus, MonoTime};
use akoe_rpc::answer_read::MessagesAnswer;
use akoe_rpc::request::MessagesRequest;
use akoe_rpc::views::UnitView;
use akoe_rpc::{NotFoundOf, RpcError};
use akoe_store::{ConversationVenue, quota_reached};
use akoe_units::Moment;

use super::answer::{self, Answering};
use super::holding::{Held, held};
use super::observe::{self, no_adapter, observe_now};
use super::record::Found;
use super::{failed, keeper};
use crate::actor::AccountCtx;
use crate::log::Line;

/// The declared scope a block names (§FS-interfaces.1.2).
pub fn scope_of(ctx: &AccountCtx, name: &akoe_model::ScopeName) -> Result<Scope, RpcError> {
    ctx.config
        .source(name)
        .map(|s| s.scope.clone())
        .ok_or_else(|| RpcError::not_found(NotFoundOf::Source, format!("{} {name}", ctx.name())))
}

/// How the account vouches now: by the conversations a read just found, or by
/// a keeper's lease up to its frontier.
pub enum Vouched {
    /// A reader's read that completed now.
    Read(Vec<Found>),
    /// A keeper's lease.
    Lease,
}

/// Vouches for the account now, or says why it cannot (§AR-overview.4.1).
pub async fn vouch(ctx: &mut AccountCtx, scope: &Scope) -> Result<Vouched, RpcError> {
    if let Some(q) = ctx.config.quota {
        let bytes = ctx.store.record_bytes().map_err(failed)?;
        if quota_reached(bytes, q.bytes) {
            return Err(RpcError::cannot_vouch(&CannotVouch::QuotaFull {
                bytes: q.bytes,
            }));
        }
    }
    if ctx.adapters.reader.is_some() {
        return observe_now(ctx, scope).await.map(Vouched::Read);
    }
    let Some(status) = ctx.lease_status() else {
        return Err(no_adapter(ctx));
    };
    let gap = {
        let tx = ctx.store.read().map_err(failed)?;
        tx.gaps()
            .map_err(failed)?
            .into_iter()
            .find(|g| g.acknowledged.is_none())
    };
    match (status, gap) {
        (_, Some(g)) => Err(RpcError::cannot_vouch(&CannotVouch::Gap(g.interval))),
        (LeaseStatus::NotHeld(why), None) => Err(RpcError::cannot_vouch(&why)),
        (LeaseStatus::Held(frontier), None) => {
            // Units close only as far as the lease vouches (§AR-overview.4.1).
            let moment = Moment::new(ctx.now(), Some(frontier.position));
            keeper::check_streams(ctx, moment)?;
            Ok(Vouched::Lease)
        }
    }
}

/// `messages`, run on the account's actor.
pub async fn on_actor(
    ctx: &mut AccountCtx,
    req: MessagesRequest,
) -> Result<MessagesAnswer, RpcError> {
    let started = ctx.mono();
    let scope = scope_of(ctx, &req.scope)?;
    let vouched = vouch(ctx, &scope).await?;
    let units = units(ctx, &scope, &vouched)?;
    log(ctx, started, units.len());
    let precision = ctx.facts.as_ref().map(|f| f.precision);
    let precision = precision.ok_or_else(|| no_adapter(ctx))?;
    Ok(MessagesAnswer { precision, units })
}

fn log(ctx: &AccountCtx, started: MonoTime, units: usize) {
    Line::new("answered")
        .account(ctx.name())
        .count("units", units as u64)
        .duration(ctx.mono().0.saturating_sub(started.0))
        .info();
}

/// The units `scope` answers now, built in one read transaction.
pub fn units(
    ctx: &mut AccountCtx,
    scope: &Scope,
    vouched: &Vouched,
) -> Result<Vec<UnitView>, RpcError> {
    let owner = observe::owner(ctx)?;
    let facts = ctx.facts.clone().ok_or_else(|| no_adapter(ctx))?;
    let from = ctx
        .config
        .mail
        .as_ref()
        .and_then(|m| m.address.parse().ok());
    let found: BTreeMap<ConversationKey, &Found> = match vouched {
        Vouched::Read(found) => found
            .iter()
            .filter(|f| f.selected)
            .map(|f| (f.key, f))
            .collect(),
        Vouched::Lease => BTreeMap::new(),
    };
    let tx = ctx.store.read().map_err(failed)?;
    let a = Answering {
        facts: &facts,
        uuid: tx.account().map_err(failed)?.uuid,
        owner: &owner,
        from,
        sent: match &scope.network {
            NetworkScope::Mail(m) => m.sent.clone(),
            NetworkScope::Chat(_) => None,
        },
        descriptors: facts.can_send && ctx.config.replies,
        provenance: false,
    };
    let mut out = Vec::new();
    for unit in tx.reported_units().map_err(failed)? {
        let conv = tx.conversation_known(unit.conversation).map_err(failed)?;
        let members = tx.members(unit.id).map_err(failed)?;
        match held(&ctx.config, scope, &conv, &members) {
            Held::Yes => {}
            Held::No => continue,
            Held::Unsupported => {
                return Err(RpcError::cannot_vouch(&CannotVouch::UnsupportedMapping));
            }
        }
        let read = conv.venue == ConversationVenue::MailThread;
        let f = found.get(&conv.canonical).copied();
        if read && f.is_none() {
            continue;
        }
        if let Some(view) = answer::unit_view(&tx, &a, &unit, &conv, f)? {
            out.push(view);
        }
    }
    Ok(out)
}
