//! `thread` and `wait` on the account's actor (§AR-rpc.2.1, §FS-interfaces.4.2,
//! §FS-interfaces.4.4).
//!
//! `thread` resolves a native thread's, a unit's or a stream's id and answers
//! the thread, or the whole stream with its closed and retired units, each
//! message with its unit, revision, deletion and operation, and every id merged
//! with it. A live unit carries a descriptor wherever the account can send,
//! since `akoe send --reply-to` reads it there and `replies` does not govern
//! that. On mail, whose words are not kept, it reads the server first, as
//! `messages` does, and cannot vouch when that read does not finish.
//!
//! `wait` observes the account once, as `messages` would, and answers what
//! moved after the cursor: the account's observation sequence, with the time
//! of its last restore if it was ever restored (§AR-rpc.2). A cursor that is
//! empty, malformed, ahead of the sequence or from before the restore cannot
//! be compared, and is answered so the caller looks.

use std::collections::BTreeMap;

use akoe_model::ConversationKey;
use akoe_rpc::answer_read::{ThreadAnswer, WaitAnswer};
use akoe_rpc::request::{ThreadRequest, WaitRequest};
use akoe_rpc::views::{Cursor, MergeView};
use akoe_rpc::{NotFoundOf, RpcError};
use akoe_store::{ConversationVenue, Tx};

use super::answer::{self, Answering};
use super::failed;
use super::messages::{Vouched, vouch};
use super::observe::{self, no_adapter};
use super::record::Found;
use crate::actor::AccountCtx;

/// `thread`, run on the account's actor.
pub async fn on_actor(ctx: &mut AccountCtx, req: ThreadRequest) -> Result<ThreadAnswer, RpcError> {
    let resolved = {
        let tx = ctx.store.read().map_err(failed)?;
        tx.resolve_reported(&req.conversation).map_err(failed)?
    };
    let resolved = resolved.ok_or_else(|| {
        RpcError::not_found(NotFoundOf::Conversation, format!("{}", req.conversation))
    })?;
    let mail = {
        let tx = ctx.store.read().map_err(failed)?;
        tx.conversation_known(resolved.conversation)
            .map_err(failed)?
            .venue
            == ConversationVenue::MailThread
    };
    let mut found: BTreeMap<ConversationKey, Found> = BTreeMap::new();
    if mail {
        for scope in ctx.config.scopes() {
            for f in observe::observe_now(ctx, &scope).await? {
                found.insert(f.key, f);
            }
        }
    }
    let owner = observe::owner(ctx)?;
    let facts = ctx.facts.clone().ok_or_else(|| no_adapter(ctx))?;
    let from = ctx
        .config
        .mail
        .as_ref()
        .and_then(|m| m.address.parse().ok());
    let tx = ctx.store.read().map_err(failed)?;
    let a = Answering {
        facts: &facts,
        uuid: tx.account().map_err(failed)?.uuid,
        owner: &owner,
        from,
        sent: akoe_net_mail::MailFolders::from_scopes(&ctx.config.scopes()).sent,
        descriptors: facts.can_send,
        provenance: true,
    };
    let conv = tx
        .conversation_known(resolved.conversation)
        .map_err(failed)?;
    let mut units = Vec::new();
    for unit in tx.units_of(conv.key).map_err(failed)? {
        let f = if mail {
            Some(
                found
                    .get(&conv.canonical)
                    .cloned()
                    .unwrap_or_else(|| empty(conv.canonical)),
            )
        } else {
            None
        };
        units.push(answer::thread_unit(&tx, &a, &unit, &conv, f.as_ref())?);
    }
    Ok(ThreadAnswer {
        conversation: conv.reported.clone(),
        units,
        merged: merged(&tx, conv.key)?,
    })
}

/// A mail thread of which the read found nothing on the server.
fn empty(key: ConversationKey) -> Found {
    Found {
        key,
        name: None,
        link: None,
        selected: false,
        messages: Vec::new(),
    }
}

fn merged(tx: &Tx<'_>, key: ConversationKey) -> Result<Vec<MergeView>, RpcError> {
    Ok(tx
        .merges_of(key)
        .map_err(failed)?
        .into_iter()
        .map(|m| MergeView {
            id: m.other_id,
            found_at: m.found_at,
        })
        .collect())
}

/// The cursor prefix, a word no other cursor shares.
const PREFIX: &str = "c:";

/// `wait`, run on the account's actor.
pub async fn wait_on_actor(ctx: &mut AccountCtx, req: WaitRequest) -> Result<WaitAnswer, RpcError> {
    for scope in ctx.config.scopes() {
        if let Vouched::Lease = vouch(ctx, &scope).await? {
            // A keeper's lease vouches for every scope at once.
            break;
        }
    }
    let tx = ctx.store.read().map_err(failed)?;
    let restored = tx.account().map_err(failed)?.restore.map(|r| r.restored_at);
    let sequence = tx.sequence().map_err(failed)?;
    let mark = restored.map(|r| format!("/r{}", r.unix_nanos()));
    let cursor = Cursor(format!(
        "{PREFIX}{sequence}{}",
        mark.as_deref().unwrap_or("")
    ));
    let after = req
        .after
        .0
        .strip_prefix(PREFIX)
        .and_then(|rest| match &mark {
            Some(m) => rest.strip_suffix(m.as_str()),
            None => Some(rest).filter(|r| !r.contains('/')),
        })
        .and_then(|n| n.parse::<u64>().ok())
        .filter(|n| *n <= sequence);
    let Some(after) = after else {
        return Ok(WaitAnswer {
            cursor,
            conversations: Vec::new(),
            inbound: false,
            incomparable: true,
        });
    };
    let moved = tx.moved_since(after).map_err(failed)?;
    let mut conversations = Vec::new();
    for unit in moved.units {
        let u = tx.unit_known(unit).map_err(failed)?;
        // A retired unit, or one with no member yet, is not reported (§AR-store.2.1).
        if !u.retired && u.members > 0 && !conversations.contains(&u.reported) {
            conversations.push(u.reported);
        }
    }
    Ok(WaitAnswer {
        cursor,
        conversations,
        inbound: moved.inbound,
        incomparable: false,
    })
}
