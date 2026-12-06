//! A reader's vouching: a read of the declared scope that completes now, and
//! what it observed written in one transaction before any answer is built
//! from it (§AR-overview.4.1, §AR-networks.4, §FS-record.1.2).
//!
//! The read refills the mail index as it goes, each refill a short
//! transaction of its own, because the index is cache ([`super::cache`]), and
//! each held to the quota, which measures the index too. What it observed is
//! then recorded at once, or, where the record would pass its quota, not at
//! all, and the source fails naming the quota (§FS-record.4.3).
//! A read that does not finish writes nothing of what it saw, and the source
//! cannot vouch, naming what did not finish.

use akoe_ledger::{LedgerStore, LedgerTx};
use akoe_model::diagnosis::CannotVouch;
use akoe_model::scope::NetworkScope;
use akoe_model::{PersonId, Scope};
use akoe_net::facts::WordsKept;
use akoe_net::observation::ObservedConversation;
use akoe_rpc::RpcError;
use akoe_units::Moment;

use super::cache::StoreCache;
use super::failed;
use super::record::{self, Found, Recording};
use crate::actor::AccountCtx;
use crate::kill::DaemonPoint;
use crate::ledger_store::LedgerDb;
use crate::log::Line;

/// The owner's identities on the account's network, with every alias the
/// store holds of them (§FS-names.4.2, §FS-names.4.4).
pub fn owner(ctx: &mut AccountCtx) -> Result<Vec<PersonId>, RpcError> {
    let mut ids = ctx.owner.clone();
    let tx = ctx.store.read().map_err(failed)?;
    for id in &ctx.owner {
        for alias in tx.person_aliases(id).map_err(failed)? {
            if !ids.contains(&alias) {
                ids.push(alias);
            }
        }
    }
    Ok(ids)
}

/// Why an account with no adapter cannot vouch (§FS-interfaces.2.1).
pub fn no_adapter(ctx: &AccountCtx) -> RpcError {
    let why = ctx.missing.as_deref().unwrap_or("no adapter");
    RpcError::new(
        akoe_rpc::ErrorCode::CannotVouch,
        format!("cannot vouch: {why}"),
    )
}

/// Reads `scope` now and records what the read observed, in one transaction,
/// handing back each conversation as found with its messages' words.
///
/// This is also the send path's way to the server's present state, such as
/// the headers a reply's composition reads from the refilled mail index or
/// the words a stale refusal's `BODY.PEEK` would name (§AR-networks.4): it
/// opens its own connection, as every mail read does, and records what it
/// found like any read.
pub async fn observe_now(ctx: &mut AccountCtx, scope: &Scope) -> Result<Vec<Found>, RpcError> {
    let sent = match &scope.network {
        NetworkScope::Mail(m) => m.sent.clone(),
        NetworkScope::Chat(_) => None,
    };
    let quota = ctx.config.quota.map(|q| q.bytes);
    let read = match ctx.adapters.reader.as_mut() {
        Some(reader) => {
            let mut cache = StoreCache::new(&mut ctx.store, sent, quota);
            reader.observe(scope, &mut cache).await
        }
        None => return Err(no_adapter(ctx)),
    };
    ctx.kill.reached_daemon(DaemonPoint::MidObserve);
    let observation = match read {
        Ok(o) => o,
        Err(f) => {
            Line::new("read failed")
                .account(ctx.name())
                .outcome("cannot-vouch")
                .warn();
            return Err(RpcError::cannot_vouch(&f.diagnosis));
        }
    };
    let now = ctx.now();
    write(
        ctx,
        Some(scope),
        &observation.conversations,
        Moment::vouched_now(now),
    )
}

/// Writes observed conversations in one transaction; what would take the
/// record past its quota is not written, and the source fails
/// (§FS-record.4.3.1).
pub fn write(
    ctx: &mut AccountCtx,
    scope: Option<&Scope>,
    conversations: &[ObservedConversation],
    moment: Moment,
) -> Result<Vec<Found>, RpcError> {
    let owner = owner(ctx)?;
    let words = ctx.facts.as_ref().map_or(WordsKept::Record, |f| f.words);
    let quota = ctx.config.quota.map(|q| q.bytes);
    let side = ctx.side(None);
    let how = Recording {
        account: &ctx.config,
        owner: &owner,
        words,
        scope,
        moment,
    };
    let mut db = LedgerDb::new(&mut ctx.store, &*ctx.clock, side);
    let mut tx = db
        .begin()
        .map_err(|e| RpcError::internal(format!("the ledger: {e}")))?;
    let mut found = Vec::with_capacity(conversations.len());
    for c in conversations {
        found.push(record::conversation(&mut tx, &how, c, moment.now)?);
    }
    // A later conversation of the read may have merged an earlier one.
    for f in &mut found {
        f.key = tx.store().canonical(f.key).map_err(failed)?;
    }
    let found = record::by_thread(found);
    if let Some(q) = quota
        && tx.store().record_bytes().map_err(failed)? > q
    {
        return Err(RpcError::cannot_vouch(&CannotVouch::QuotaFull { bytes: q }));
    }
    tx.commit()
        .map_err(|e| RpcError::internal(format!("the ledger: {e}")))?;
    Line::new("observed")
        .account(&ctx.config.name)
        .count("conversations", found.len() as u64)
        .info();
    Ok(found)
}
