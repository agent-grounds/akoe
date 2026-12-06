//! The ledger's methods: `reply`, `send` and `settle` on `send.sock`, and
//! `operation` on `read.sock` (§AR-overview.2, §AR-rpc.2).
//!
//! Admission is one transaction on the account's actor (§AR-ledger.2); the
//! attempt is marked and committed there, made off the actor so its reads go
//! on, and recorded back on it (§AR-ledger.3): take the sender out of
//! [`crate::actor::AccountCtx::adapters`], run `Sender::attempt`, and come back
//! through [`AccountHandle::run`] to record. Every kill point is reached
//! through [`crate::actor::AccountCtx::kill`] (§AR-testing.5). The caller's uid
//! is [`Ctx::peer`]'s, recorded on every operation admitted (§AR-overview.2).

use akoe_rpc::RpcError;
use akoe_rpc::answer_read::OperationAnswer;
use akoe_rpc::answer_send::{ReplyAnswer, SendAnswer};
use akoe_rpc::request::{OperationRequest, ReplyRequest, SendRequest, SettleRequest};
use akoe_rpc::views::Done;

use crate::actor::AccountHandle;
use crate::server::Ctx;
use crate::stub::not_built;

/// `reply`: ephor's reply through `akoe-forge` (§AR-overview.4.2,
/// §AR-forge.3).
pub async fn reply(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: ReplyRequest,
) -> Result<ReplyAnswer, RpcError> {
    Err(not_built())
}

/// `send`: `akoe send` (§AR-overview.4.2, §FS-interfaces.4.1).
pub async fn send(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: SendRequest,
) -> Result<SendAnswer, RpcError> {
    Err(not_built())
}

/// `settle`: put one unit away at its network; no operation
/// (§AR-overview.4.3, §AR-rpc.2.3).
pub async fn settle(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: SettleRequest,
) -> Result<Done, RpcError> {
    Err(not_built())
}

/// `operation`: an operation and its evidence (§FS-interfaces.4.3).
pub async fn operation(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: OperationRequest,
) -> Result<OperationAnswer, RpcError> {
    Err(not_built())
}
