//! The read methods, answered on `read.sock` (§AR-overview.2, §AR-rpc.2):
//! `messages`, `thread` and `wait` on one account's actor; `status`,
//! `attention`, `config-show` and `config-sources` across every account.
//!
//! An account's read reaches its state only through its actor
//! ([`AccountHandle::run`], [`AccountHandle::run_async`]), and writes what it
//! observed in one transaction before it answers (§AR-overview.4.1). A
//! message's generation is the ledger's to advance: record it through
//! [`crate::ledger_store::observe`] (§AR-ledger.5).

mod status;

pub use status::status;

use akoe_rpc::RpcError;
use akoe_rpc::answer_read::{
    AttentionAnswer, ConfigShowAnswer, ConfigSourcesAnswer, MessagesAnswer, ThreadAnswer,
    WaitAnswer,
};
use akoe_rpc::request::{
    AttentionRequest, ConfigShowRequest, ConfigSourcesRequest, MessagesRequest, ThreadRequest,
    WaitRequest,
};

use crate::actor::AccountHandle;
use crate::server::Ctx;
use crate::stub::not_built;

/// `messages`: the units in a source's scope, after a read that vouches
/// (§AR-overview.4.1, §AR-rpc.2.1).
pub async fn messages(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: MessagesRequest,
) -> Result<MessagesAnswer, RpcError> {
    Err(not_built())
}

/// `thread`: a thread, or a unit's or stream's whole stream
/// (§AR-rpc.2.1, §FS-interfaces.4.2).
pub async fn thread(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: ThreadRequest,
) -> Result<ThreadAnswer, RpcError> {
    Err(not_built())
}

/// `wait`: one observation, and what moved after the cursor
/// (§FS-interfaces.4.4, §AR-rpc.2.5).
pub async fn wait(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: WaitRequest,
) -> Result<WaitAnswer, RpcError> {
    Err(not_built())
}

/// `attention`: the items of Akoe's own status row (§AR-rpc.2.4).
pub async fn attention(_ctx: &Ctx, _req: AttentionRequest) -> Result<AttentionAnswer, RpcError> {
    Err(not_built())
}

/// `config-show`: each account's declared scope and what it leaves out
/// (§AR-rpc.2, §FS-record.7).
pub async fn config_show(
    _ctx: &Ctx,
    _req: ConfigShowRequest,
) -> Result<ConfigShowAnswer, RpcError> {
    Err(not_built())
}

/// `config-sources`: what Akoe proposes for ephor's configuration
/// (§AR-forge.5, §FS-interfaces.2.3).
pub async fn config_sources(
    _ctx: &Ctx,
    _req: ConfigSourcesRequest,
) -> Result<ConfigSourcesAnswer, RpcError> {
    Err(not_built())
}
