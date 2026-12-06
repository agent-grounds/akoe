//! Routing each method of §AR-rpc.2 to its account's actor and on to its
//! function in [`crate::read`], [`crate::send`] or [`crate::admin`].
//!
//! A request that names an account goes to that account's actor; one naming
//! none (`status`, `attention`, the configuration, `backup`, `restore`,
//! `reload`) is the daemon's. `retire` and `purge` may name a row key instead,
//! whose provider `akoed` resolves through the sources of its own
//! configuration (§AR-rpc.2.2). An unknown account is `not-found` of
//! `account`, an unknown provider `not-found` of `source` (§AR-rpc.1).
//! What each method answers is decided in its module; a client renders it.

use akoe_model::{ConversationId, ProviderName, ScopeName};
use akoe_rpc::frame::{self, Answer};
use akoe_rpc::request::UnitTarget;
use akoe_rpc::{ErrorCode, Method, NotFoundOf, Request, RpcError};
use serde::Serialize;

use crate::actor::AccountHandle;
use crate::log::Line;
use crate::server::{Conn, Ctx, PairIo};
use crate::{admin, read, send};

/// The unit `retire` or `purge` names, its row key resolved (§AR-rpc.2.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitRef {
    /// The scope the row's source reads, for a row key; none when the request
    /// named the account itself.
    pub scope: Option<ScopeName>,
    /// The unit's reported id.
    pub unit: ConversationId,
}

/// Routes to the account `$account` names, or answers its `not-found`.
macro_rules! on {
    ($account:expr, |$a:ident| $call:expr) => {
        match $account {
            Ok(handle) => {
                let $a = &handle;
                line($call.await)
            }
            Err(e) => line::<()>(Err(e)),
        }
    };
}

/// Answers `request` and returns the answer line; `pair` writes its progress
/// on `conn` first (§AR-rpc.1.1).
pub async fn dispatch(ctx: &Ctx, request: Request, conn: &mut Conn) -> String {
    let method = request.method();
    let d = &ctx.daemon;
    let line = match request {
        Request::Messages(r) => on!(d.account(&r.account), |a| read::messages(ctx, a, r)),
        Request::Thread(r) => on!(d.account(&r.account), |a| read::thread(ctx, a, r)),
        Request::Operation(r) => on!(d.account(&r.account), |a| send::operation(ctx, a, r)),
        Request::Wait(r) => on!(d.account(&r.account), |a| read::wait(ctx, a, r)),
        Request::Status(r) => line(read::status(ctx, r).await),
        Request::Attention(r) => line(read::attention(ctx, r).await),
        Request::ConfigShow(r) => line(read::config_show(ctx, r).await),
        Request::ConfigSources(r) => line(read::config_sources(ctx, r).await),
        Request::Reply(r) => on!(d.account(&r.account), |a| send::reply(ctx, a, r)),
        Request::Send(r) => on!(d.account(&r.account), |a| send::send(ctx, a, r)),
        Request::Settle(r) => on!(d.account(&r.account), |a| send::settle(ctx, a, r)),
        Request::Pair(r) => {
            // The handle is let go at once: a pairing holds no account while
            // it waits on its person (§AR-overview.5.1).
            let answer = match d.account(&r.account).map(drop) {
                Ok(()) => admin::pair(ctx, r, &mut conn.pair()).await,
                Err(e) => Err(e),
            };
            log(method, &answer);
            return PairIo::end(answer);
        }
        Request::Retire(r) => match unit(ctx, &r.target) {
            Ok((a, u)) => line(admin::retire(ctx, &a, u, r).await),
            Err(e) => line::<()>(Err(e)),
        },
        Request::Purge(r) => match unit(ctx, &r.target) {
            Ok((a, u)) => line(admin::purge(ctx, &a, u, r).await),
            Err(e) => line::<()>(Err(e)),
        },
        Request::Resolve(r) => on!(d.account(&r.account), |a| admin::resolve(ctx, a, r)),
        Request::AckGap(r) => on!(d.account(&r.account), |a| admin::ack_gap(ctx, a, r)),
        Request::ResetIdentity(r) => {
            on!(d.account(&r.account), |a| admin::reset_identity(ctx, a, r))
        }
        Request::Backup(r) => line(admin::backup(ctx, r).await),
        Request::Restore(r) => line(admin::restore(ctx, r).await),
        Request::ReleaseRestore(r) => {
            on!(d.account(&r.account), |a| admin::release_restore(ctx, a, r))
        }
        Request::Reload(r) => line(admin::reload(ctx, r).await),
    };
    log(method, &line.1);
    line.0
}

/// The answer line, and its error code where it is an error.
type Answered = (String, Result<(), ErrorCode>);

fn line<T: Serialize>(answer: Result<T, RpcError>) -> Answered {
    let code = answer.as_ref().map(|_| ()).map_err(|e| e.code);
    (frame::encode_answer(&Answer::from(answer)), code)
}

/// Resolves what `retire` or `purge` names to its account and unit
/// (§AR-rpc.2.2).
fn unit(ctx: &Ctx, target: &UnitTarget) -> Result<(AccountHandle, UnitRef), RpcError> {
    match target {
        UnitTarget::Unit { account, unit } => Ok((
            ctx.daemon.account(account)?,
            UnitRef {
                scope: None,
                unit: unit.clone(),
            },
        )),
        UnitTarget::Row { row } => {
            let (provider, id) = row
                .split_once(':')
                .ok_or_else(|| RpcError::not_found(NotFoundOf::Source, row))?;
            let provider: ProviderName = provider
                .parse()
                .map_err(|_| RpcError::not_found(NotFoundOf::Source, provider))?;
            let (account, source) = ctx.daemon.source(&provider)?;
            let unit = id
                .parse()
                .map_err(|_| RpcError::not_found(NotFoundOf::Conversation, id))?;
            Ok((
                account,
                UnitRef {
                    scope: Some(source.scope.name.clone()),
                    unit,
                },
            ))
        }
    }
}

fn log<T>(method: Method, answer: &Result<T, impl Coded>) {
    let outcome = match answer {
        Ok(_) => "ok",
        Err(e) => code_word(e.code()),
    };
    Line::new("request").method(method).outcome(outcome).info();
}

trait Coded {
    fn code(&self) -> ErrorCode;
}

impl Coded for RpcError {
    fn code(&self) -> ErrorCode {
        self.code
    }
}

impl Coded for ErrorCode {
    fn code(&self) -> ErrorCode {
        *self
    }
}

fn code_word(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::Refused => "refused",
        ErrorCode::Failed => "failed",
        ErrorCode::Rejected => "rejected",
        ErrorCode::CannotVouch => "cannot-vouch",
        ErrorCode::Unavailable => "unavailable",
        ErrorCode::NotFound => "not-found",
        ErrorCode::WrongSocket => "wrong-socket",
        ErrorCode::Internal => "internal",
    }
}
