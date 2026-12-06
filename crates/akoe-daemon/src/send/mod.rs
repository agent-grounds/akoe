//! The ledger's methods: `reply`, `send` and `settle` on `send.sock`, and
//! `operation` on `read.sock` (§AR-overview.2, §AR-rpc.2).
//!
//! `reply` and `send` run as §AR-overview.4.2 says: the descriptor is read,
//! the actor admits or refuses the request in one transaction, the lookup
//! first ([`admit`]); an admitted operation is marked `attempting` and
//! committed, its frozen bytes go to the adapter for one attempt on a task the
//! actor owns, and the outcome comes back to the actor to be recorded with the
//! generation it advances ([`attempt`]). A request identical to one in flight
//! joins it and is answered with its outcome. A client killed at its timeout
//! ends only its own wait (§FS-sending.5.1). Each answer goes on the wire as
//! its method says ([`answer`]). Work an acceptance owes is done by the
//! follow-up pass ([`follow_up`]). The caller's uid is [`Ctx::peer`]'s,
//! recorded on every operation admitted (§AR-overview.2).
//!
//! `settle` moves a mail thread to the archive folder or refuses
//! ([`settle`]); `operation` reads one operation back ([`operation`]).

mod admit;
mod answer;
mod attempt;
pub mod follow_up;
mod operation;
mod settle;
mod state;

pub use state::SendState;

pub(crate) use attempt::record_unrecorded;

use akoe_ledger::{Asked, Request};
use akoe_model::payload::SendPayload;
use akoe_model::{
    AccountUuid, ConversationKey, DescriptorError, Generation, Network, ReplyDescriptor, StreamId,
};
use akoe_rpc::RpcError;
use akoe_rpc::answer_read::OperationAnswer;
use akoe_rpc::answer_send::{ReplyAnswer, SendAnswer};
use akoe_rpc::request::{OperationRequest, ReplyRequest, SendRequest, SettleRequest};
use akoe_rpc::views::Done;

use crate::actor::AccountHandle;
use crate::server::Ctx;

/// `reply`: ephor's reply through `akoe-forge` (§AR-overview.4.2,
/// §AR-forge.3, §AR-forge.4).
pub async fn reply(
    ctx: &Ctx,
    account: &AccountHandle,
    req: ReplyRequest,
) -> Result<ReplyAnswer, RpcError> {
    let target = ReplyDescriptor::from_value(&req.target).map_err(|e| answer::descriptor(&e))?;
    let request = Request {
        uid: ctx.peer.uid,
        asked: Asked::Reply {
            target,
            text: req.text,
        },
        headers: None,
    };
    answer::reply(admit::press(account, request).await?)
}

/// `send`: `akoe send` (§AR-overview.4.2, §FS-interfaces.4.1,
/// §FS-sending.7).
pub async fn send(
    ctx: &Ctx,
    account: &AccountHandle,
    req: SendRequest,
) -> Result<SendAnswer, RpcError> {
    let payload = payload_of(&req)?;
    let stream = match account.network() {
        Network::Mail => None,
        _ => req.to.first().and_then(|to| to.parse::<StreamId>().ok()),
    };
    let request = Request {
        uid: ctx.peer.uid,
        asked: Asked::Send {
            as_project: req.as_project,
            key: req.key.clone(),
            payload,
            stream,
        },
        headers: None,
    };
    let answered = admit::press(account, request).await?;
    Ok(answer::send(req.key, answered))
}

/// The payload `send` admits. A `--reply-to` descriptor of a version this
/// Akoe does not know is checked only after the key's own lookup and the
/// restored hold (§AR-ledger.2.1), so it goes to admission keeping its version
/// and naming nothing in this ledger, its identity its own, and the ledger
/// refuses it in turn; only a target that is no descriptor is refused here.
fn payload_of(req: &SendRequest) -> Result<SendPayload, RpcError> {
    match req.payload() {
        Ok(payload) => Ok(payload),
        Err(DescriptorError::UnknownVersion(version)) => {
            let mut payload = SendRequest {
                reply_to: None,
                ..req.clone()
            }
            .payload()
            .map_err(|e| answer::descriptor(&e))?;
            payload.reply_to = Some(ReplyDescriptor {
                akoe: version,
                account: AccountUuid(uuid::Uuid::nil()),
                // No conversation has key 0, so the hold names none.
                conversation: ConversationKey(0),
                generation: Generation(0),
            });
            Ok(payload)
        }
        Err(e) => Err(answer::descriptor(&e)),
    }
}

/// `settle`: put one unit away at its network; no operation
/// (§AR-overview.4.3, §AR-rpc.2.3, §AR-forge.6).
pub async fn settle(
    _ctx: &Ctx,
    account: &AccountHandle,
    req: SettleRequest,
) -> Result<Done, RpcError> {
    account
        .run_async(move |ctx| {
            Box::pin(async move { settle::run(ctx, &req).await }) as crate::actor::BoxFuture<'_, _>
        })
        .await?
}

/// `operation`: an operation and its evidence (§FS-interfaces.4.3).
pub async fn operation(
    _ctx: &Ctx,
    account: &AccountHandle,
    req: OperationRequest,
) -> Result<OperationAnswer, RpcError> {
    account.run(move |ctx| operation::read(ctx, &req)).await?
}
