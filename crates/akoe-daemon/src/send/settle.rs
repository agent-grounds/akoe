//! `settle`: put one conversation away at its network, which is an act of the
//! network's alone and no operation (§AR-overview.4.3, §AR-forge.6,
//! §FS-interfaces.3.3).
//!
//! The actor first checks that the account can settle, refusing with the
//! reason where it cannot: a stream, a native thread on a network with no
//! archive of the owner's own, a Gmail account until the move is proven, a
//! scope that reads no archive folder. It then resolves the reported id to
//! the thread, which the request's own source must hold now, or it is not
//! found under that source (§FS-names.6.1), names its messages by every `Message-ID` the record holds and
//! by where the mail index holds them, and lends them to the settler with the
//! archive folder of the request's own scope (§FS-interfaces.3.3.1), whose
//! `UID MOVE` runs on a connection of its own (§AR-networks.4). It runs as one
//! visit to the actor, so it never overlaps a read, and writes nothing to the
//! record: no generation, no unit, no ledger row.

use std::collections::BTreeSet;

use akoe_config::{Account, Source};
use akoe_model::diagnosis::SettleRefusal;
use akoe_model::scope::NetworkScope;
use akoe_model::{ConversationId, NativeId, Network, OperationState};
use akoe_net::settle::{Settle, ThreadRef};
use akoe_rpc::request::SettleRequest;
use akoe_rpc::views::Done;
use akoe_rpc::{NotFoundOf, RpcError};
use akoe_store::{ConversationRecord, ConversationVenue};

use crate::actor::{AccountCtx, BoxFuture};
use crate::log::Line;
use crate::read::holding::{Held, held};

/// Settles what `req` names, on the actor.
pub(crate) fn run<'a>(
    ctx: &'a mut AccountCtx,
    req: &'a SettleRequest,
) -> BoxFuture<'a, Result<Done, RpcError>> {
    Box::pin(async move {
        let thread = match prepare(ctx, req) {
            Ok(t) => t,
            Err(e) => return Err(e),
        };
        let Some(settler) = ctx.adapters.settler.as_deref_mut() else {
            // No adapter at all, such as an account not yet paired: a defect of
            // the setup, not an answer about the server.
            let why = ctx
                .missing
                .clone()
                .unwrap_or_else(|| "no adapter".to_owned());
            return Err(RpcError::internal(why));
        };
        let settled = settler.settle(&thread).await;
        let line = Line::new("settle")
            .account(&ctx.config.name)
            .conv(thread.conversation);
        match settled {
            Settle::Settled => {
                line.outcome("settled").info();
                Ok(Done {})
            }
            Settle::Refused(why) => {
                line.outcome("refused").info();
                Err(RpcError::settle_refused(&why))
            }
            Settle::Failed(why) => {
                line.outcome("failed").warn();
                Err(RpcError::settle_failed(why))
            }
        }
    })
}

/// The account's checks and the thread to move, or why there is none.
fn prepare(ctx: &mut AccountCtx, req: &SettleRequest) -> Result<ThreadRef, RpcError> {
    let refused = |why: SettleRefusal| Err(RpcError::settle_refused(&why));
    let network = ctx.config.network;
    if matches!(network, Network::WhatsApp | Network::Signal)
        || req.conversation.as_unit().is_some()
    {
        return refused(SettleRefusal::Stream);
    }
    let scope = ctx
        .config
        .sources
        .iter()
        .find(|s| s.scope.name == req.scope)
        .ok_or_else(|| RpcError::not_found(NotFoundOf::Source, &req.scope))?;
    if network == Network::Mail {
        if ctx.config.mail.as_ref().is_some_and(|m| m.gmail) {
            return refused(SettleRefusal::GmailUnproven);
        }
        if !matches!(&scope.scope.network, NetworkScope::Mail(m) if m.archive.is_some()) {
            return refused(SettleRefusal::NoArchiveFolder);
        }
    }
    let store =
        |e: akoe_store::StoreError| RpcError::internal(format!("the store cannot be read: {e}"));
    let tx = ctx.store.read().map_err(store)?;
    let resolved = tx
        .resolve_reported(&req.conversation)
        .map_err(store)?
        .ok_or_else(|| RpcError::not_found(NotFoundOf::Conversation, &req.conversation))?;
    let key = resolved.conversation;
    let conv = tx.conversation(key).map_err(store)?;
    match conv.as_ref().map(|c| &c.venue) {
        Some(ConversationVenue::Stream(_)) => return refused(SettleRefusal::Stream),
        Some(ConversationVenue::Thread(_)) => {
            return refused(SettleRefusal::NoArchiveOfOwnersOwn(network.as_str()));
        }
        Some(ConversationVenue::MailThread) | None => {}
    }
    // Only the source holding the thread reads the archive it would move into (§FS-names.6.1).
    if let Some(conv) = &conv
        && held(&ctx.config, &scope.scope, conv, &[]) != Held::Yes
    {
        return Err(not_held(&ctx.config, scope, conv, &req.conversation));
    }
    let mut ids: BTreeSet<NativeId> = BTreeSet::new();
    ids.extend(
        tx.messages_of(key)
            .map_err(store)?
            .into_iter()
            .map(|m| m.native_id),
    );
    ids.extend(tx.aliases(key).map_err(store)?);
    for op in tx.operations_of(key).map_err(store)? {
        if op.state == OperationState::Accepted {
            ids.extend(op.native_id);
        }
    }
    let mut indexed = Vec::new();
    for id in &ids {
        indexed.extend(
            tx.mail_rows_of(id)
                .map_err(store)?
                .into_iter()
                .map(|r| r.location),
        );
    }
    Ok(ThreadRef {
        conversation: key,
        message_ids: ids.into_iter().collect(),
        indexed,
        archive: scope.scope.archive_folder().map(str::to_owned),
    })
}

/// A thread the request's source does not hold now, named by the row it was
/// shown under and the row it is reported under now, where a source holds it
/// (§FS-interfaces.3.3.1, §FS-names.6).
fn not_held(
    account: &Account,
    source: &Source,
    conv: &ConversationRecord,
    id: &ConversationId,
) -> RpcError {
    let row = format!("{}:{id}", source.provider);
    let holder = account
        .sources
        .iter()
        .find(|s| held(account, &s.scope, conv, &[]) == Held::Yes);
    let what = match holder {
        Some(h) => format!("{row} (it is {}:{id} now)", h.provider),
        None => row,
    };
    RpcError::not_found(NotFoundOf::Conversation, what)
}
