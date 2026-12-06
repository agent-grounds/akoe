//! `attention`: the items of Akoe's own status row, `akoe:attention`, across
//! every account, and when the list last changed (§AR-rpc.2.4,
//! §FS-interfaces.8).
//!
//! Each account answers its items from its own record on its actor: every
//! `unknown` operation with no finding, every gap no person has acknowledged,
//! pairing and quota trouble, a restore no person has released, and an
//! acknowledged gap's receipt for the period the person chose. An account
//! whose store did not open is one item, since its record cannot be read; one
//! out for its restart fails the whole answer, `unavailable`, naming it,
//! since a list without its items would end the row, while a failure keeps it
//! in ephor as last read (§AR-overview.5.1). A merge is
//! never an item (ruling V-D03). An item names its account, when it began, the
//! command that clears it and whether it asks for the person; none carries a
//! message's words. The list's time is the newest an item joined or left, from
//! the records and, where no record keeps it, from `akoed`: an account opened,
//! added or dropped. A reply's row is the source holding the unit it answered,
//! joined to that unit's id, unless it was admitted on a merged thread after
//! the merge, when Akoe cannot know which row its send was saved on.

use akoe_model::{AccountName, OperationKind};
use akoe_rpc::answer_read::{AttentionAnswer, AttentionItem, AttentionWhat};
use akoe_rpc::request::AttentionRequest;
use akoe_rpc::{ErrorCode, RpcError};
use akoe_store::{ConversationVenue, OperationRecord, TroubleKind, Tx};

use super::failed;
use super::holding::{Held, held};
use crate::actor::AccountCtx;
use crate::daemon::{RESTARTING, Seat, Unopened};
use crate::server::Ctx;

/// `attention` (§AR-rpc.2.4).
pub async fn attention(ctx: &Ctx, _req: AttentionRequest) -> Result<AttentionAnswer, RpcError> {
    let mut items = Vec::new();
    let mut changed_at = None;
    for name in ctx.daemon.names() {
        // Reached at its own visit, so a slow account holds no other (§AR-overview.5.1).
        let Some(seat) = ctx.daemon.seat(&name) else {
            continue;
        };
        let (mine, changed) = match seat {
            Seat::Open(account) => account.run(items_of).await??,
            Seat::Unopened(u) => (vec![unopened_item(&u)], Some(u.since)),
            Seat::Out(account) => {
                return Err(RpcError::new(
                    ErrorCode::Unavailable,
                    format!("{}: cannot vouch: {RESTARTING}", account.name),
                ));
            }
        };
        items.extend(mine);
        changed_at = changed_at.max(changed);
    }
    // An item that joined or left with no record keeping when, as an account dropped
    // or added (§AR-rpc.2.4).
    changed_at = changed_at.max(ctx.daemon.moved_at());
    Ok(AttentionAnswer { items, changed_at })
}

type Items = (Vec<AttentionItem>, Option<akoe_model::Timestamp>);

/// Whether the account's record lists any item now; one that cannot be read
/// may, so it says yes. A reload asks it of an account it drops or adds,
/// whose items then leave or join the list at a time no record keeps
/// (§AR-rpc.2.4).
pub(crate) fn lists_anything(ctx: &mut AccountCtx) -> bool {
    items_of(ctx).map_or(true, |(items, _)| !items.is_empty())
}

/// An account whose store did not open: it asks for the person, who makes the
/// store usable and runs `reload`, since its own items cannot be read
/// (§AR-overview.5.1).
fn unopened_item(u: &Unopened) -> AttentionItem {
    AttentionItem {
        account: u.account.name.clone(),
        since: u.since,
        resolve: "sudo -u akoe akoe reload".to_owned(),
        asks: true,
        what: AttentionWhat::Unopened,
    }
}

fn items_of(ctx: &mut AccountCtx) -> Result<Items, RpcError> {
    let now = ctx.now();
    let name = ctx.name().clone();
    let tx = ctx.store.read().map_err(failed)?;
    let rec = tx.attention(now).map_err(failed)?;
    let item = |since, resolve: String, asks, what| AttentionItem {
        account: name.clone(),
        since,
        resolve,
        asks,
        what,
    };
    let mut out = Vec::new();
    for op in &rec.operations {
        out.push(item(
            op.outcome_at.unwrap_or(op.admitted_at),
            format!(
                "sudo -u akoe akoe resolve {name} {} sent|not-sent",
                op.number
            ),
            true,
            AttentionWhat::Operation {
                operation: op.number,
                kind: op.kind,
                row: row(&tx, &ctx.config, op)?,
            },
        ));
    }
    for g in &rec.gaps {
        out.push(item(
            g.found_at,
            format!("sudo -u akoe akoe ack-gap {name} {}", g.id),
            true,
            AttentionWhat::Gap {
                gap: g.id,
                interval: g.interval,
            },
        ));
    }
    for t in &rec.troubles {
        let quota = ctx.config.quota.map_or(0, |q| q.bytes);
        let (resolve, what) = match t.kind {
            TroubleKind::SessionLost => (
                format!("sudo -u akoe akoe pair {name}"),
                AttentionWhat::Pairing {
                    trouble: "the session or grant is lost".to_owned(),
                },
            ),
            TroubleKind::Expiring => (
                format!("sudo -u akoe akoe pair {name}"),
                AttentionWhat::Pairing {
                    trouble: "the session or grant expires soon".to_owned(),
                },
            ),
            TroubleKind::QuotaWarning | TroubleKind::QuotaFull => {
                let full = t.kind == TroubleKind::QuotaFull;
                (
                    quota_remedy(&name, full),
                    AttentionWhat::Quota { bytes: quota, full },
                )
            }
        };
        out.push(item(t.found_at, resolve, true, what));
    }
    if let Some(r) = &rec.restore {
        out.push(item(
            r.restored_at,
            format!("sudo -u akoe akoe release-restore {name}"),
            true,
            AttentionWhat::Restored { copy: r.copy },
        ));
    }
    for g in &rec.receipts {
        let (Some((_, acked)), Some(until)) = (g.acknowledged, g.receipt_until) else {
            continue;
        };
        out.push(item(
            acked,
            "akoe config show".to_owned(),
            false,
            AttentionWhat::Receipt {
                gap: g.id,
                interval: g.interval,
                until,
            },
        ));
    }
    Ok((out, rec.changed_at))
}

/// A quota item's command: a purge, or raising the level the record passed,
/// `quota` for a full quota and `quota_warning` for one past its warning
/// level. The quota counts the mail index, which no purge shrinks, so a level
/// set near what the index alone takes clears only when raised
/// (§FS-interfaces.8.1, §FS-record.4.3.1).
fn quota_remedy(name: &AccountName, full: bool) -> String {
    let level = if full { "quota" } else { "quota_warning" };
    format!(
        "sudo -u akoe akoe purge {name} <conversation>, \
         or raise {level} in {name}.toml and run sudo -u akoe akoe reload"
    )
}

/// The ephor row whose saved send a reply is: the source holding the unit it
/// answered, and that unit's id (§AR-rpc.2.4); none for a send, or for a
/// reply admitted on a merged thread after the merge.
fn row(
    tx: &Tx<'_>,
    config: &akoe_config::Account,
    op: &OperationRecord,
) -> Result<Option<String>, RpcError> {
    if op.kind != OperationKind::Reply {
        return Ok(None);
    }
    // A thread has one unit, so a reply whose row recorded none answered it.
    let unit = match op.unit {
        Some(unit) => Some(unit),
        None => match tx
            .conversation_known(op.conversation)
            .map_err(failed)?
            .venue
        {
            ConversationVenue::Stream(_) => None,
            _ => tx.newest_unit(op.conversation).map_err(failed)?,
        },
    };
    let Some(unit) = unit else {
        return Ok(None);
    };
    let merged_before = tx
        .merges_of(op.conversation)
        .map_err(failed)?
        .iter()
        .any(|m| m.found_at <= op.admitted_at);
    if merged_before {
        return Ok(None);
    }
    let unit = tx.unit_known(unit).map_err(failed)?;
    let conv = tx.conversation_known(unit.conversation).map_err(failed)?;
    let members = tx.members(unit.id).map_err(failed)?;
    let source = config
        .sources
        .iter()
        .find(|s| held(config, &s.scope, &conv, &members) == Held::Yes);
    Ok(source.map(|s| format!("{}:{}", s.provider, unit.reported)))
}
