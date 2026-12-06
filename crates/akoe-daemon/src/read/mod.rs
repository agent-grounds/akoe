//! The read methods, answered on `read.sock` (§AR-overview.2, §AR-rpc.2):
//! `messages`, `thread` and `wait` on one account's actor; `status`,
//! `attention`, `config-show` and `config-sources` across every account.
//!
//! An account's read reaches its state only through its actor
//! ([`AccountHandle::run`], [`AccountHandle::run_async`]), and writes what it
//! observed in one transaction before it answers (§AR-overview.4.1). A
//! message's generation is the ledger's to advance: record it through
//! [`crate::ledger_store::observe`] (§AR-ledger.5).
//!
//! The pieces: vouching and the answer of `messages` ([`messages`]), the
//! reader's read and its one transaction ([`observe`], over [`cache`]), what an
//! observation writes ([`record`], cutting streams with [`stream`] and titling
//! units with [`title`]), which source holds a unit ([`holding`]), a unit's view
//! ([`answer`]) and each stored message's in it ([`view`]), `thread` and `wait`
//! ([`thread`]), Akoe's own mail whichever copy a read finds ([`own`]), a
//! keeper's session ([`keeper`]), the status row
//! ([`attention`]) and the configuration views ([`config`]).
//! [`observe::observe_now`] is also how `thread` reads the
//! server's present state; the send path reads a reply's headers and a stale
//! refusal's words through its sender instead, on a connection of its own and
//! outside any transaction (§AR-networks.4). [`cutting`] is how the
//! send path cuts Akoe's own accepted message on a stream (§AR-ledger.3).

mod answer;
mod attention;
pub mod cache;
mod config;
pub(crate) mod holding;
pub mod keeper;
mod messages;
pub mod observe;
mod own;
pub mod record;
mod status;
mod stream;
mod thread;
mod title;
mod view;

pub use attention::attention;
pub(crate) use attention::lists_anything;
pub use config::{config_show, config_sources};
pub use status::status;
pub use stream::{cutting, reading};

use akoe_rpc::RpcError;
use akoe_rpc::answer_read::{MessagesAnswer, ThreadAnswer, WaitAnswer};
use akoe_rpc::request::{MessagesRequest, ThreadRequest, WaitRequest};

use crate::actor::{AccountCtx, AccountHandle, BoxFuture};
use crate::server::Ctx;

/// A store failure, as the `internal` error it is; its text names tables and
/// keys, never content (§FS-privacy.2.3).
pub(crate) fn failed(e: impl std::fmt::Display) -> RpcError {
    RpcError::internal(format!("the store: {e}"))
}

/// `messages`: the units in a source's scope, after a read that vouches
/// (§AR-overview.4.1, §AR-rpc.2.1).
pub async fn messages(
    _ctx: &Ctx,
    account: &AccountHandle,
    req: MessagesRequest,
) -> Result<MessagesAnswer, RpcError> {
    account
        .run_async(move |a: &mut AccountCtx| -> BoxFuture<'_, _> {
            Box::pin(messages::on_actor(a, req))
        })
        .await?
}

/// `thread`: a thread, or a unit's or stream's whole stream
/// (§AR-rpc.2.1, §FS-interfaces.4.2).
pub async fn thread(
    _ctx: &Ctx,
    account: &AccountHandle,
    req: ThreadRequest,
) -> Result<ThreadAnswer, RpcError> {
    account
        .run_async(move |a: &mut AccountCtx| -> BoxFuture<'_, _> {
            Box::pin(thread::on_actor(a, req))
        })
        .await?
}

/// `wait`: one observation, and what moved after the cursor
/// (§FS-interfaces.4.4, §AR-rpc.2.5).
pub async fn wait(
    _ctx: &Ctx,
    account: &AccountHandle,
    req: WaitRequest,
) -> Result<WaitAnswer, RpcError> {
    account
        .run_async(move |a: &mut AccountCtx| -> BoxFuture<'_, _> {
            Box::pin(thread::wait_on_actor(a, req))
        })
        .await?
}
