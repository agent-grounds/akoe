//! The person's commands, answered on `admin.sock` alone (§AR-overview.2,
//! §AR-rpc.2, §FS-interfaces.7).
//!
//! An account's command runs on its actor ([`AccountHandle::run`]); `backup`,
//! `restore` and `reload` are the daemon's. `retire` and `purge` arrive with
//! their row key already resolved to a [`UnitRef`] (§AR-rpc.2.2). `pair` asks
//! its questions on its own connection through [`PairIo`] (§AR-rpc.1.1).
//! `reload` loads the configuration again and swaps the actors with
//! [`crate::daemon::Daemon::replace`], starting an added account with
//! [`crate::startup::open_account`].

use akoe_rpc::RpcError;
use akoe_rpc::answer_admin::{
    FilesAnswer, PairAnswer, ReloadAnswer, ResetIdentityAnswer, UnitDone,
};
use akoe_rpc::request::{
    AckGapRequest, BackupRequest, PairRequest, PurgeRequest, ReleaseRestoreRequest, ReloadRequest,
    ResetIdentityRequest, ResolveRequest, RestoreRequest, RetireRequest,
};
use akoe_rpc::views::Done;

use crate::actor::AccountHandle;
use crate::dispatch::UnitRef;
use crate::server::{Ctx, PairIo};
use crate::stub::not_built;

/// `pair`: pair and activate an account, a person's act (§FS-privacy.1,
/// §FS-record.7, §AR-rpc.1.1).
pub async fn pair(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: PairRequest,
    _io: &mut PairIo<'_>,
) -> Result<PairAnswer, RpcError> {
    Err(not_built())
}

/// `retire` (§FS-record.4.1, §AR-rpc.2.2).
pub async fn retire(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _unit: UnitRef,
    _req: RetireRequest,
) -> Result<UnitDone, RpcError> {
    Err(not_built())
}

/// `purge` (§FS-record.4.2, §AR-rpc.2.2).
pub async fn purge(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _unit: UnitRef,
    _req: PurgeRequest,
) -> Result<UnitDone, RpcError> {
    Err(not_built())
}

/// `resolve`: a person's finding on an `unknown` (§AR-ledger.6).
pub async fn resolve(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: ResolveRequest,
) -> Result<Done, RpcError> {
    Err(not_built())
}

/// `ack-gap` (§FS-record.3.4).
pub async fn ack_gap(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: AckGapRequest,
) -> Result<Done, RpcError> {
    Err(not_built())
}

/// `reset-identity` (§FS-names.4.3).
pub async fn reset_identity(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: ResetIdentityRequest,
) -> Result<ResetIdentityAnswer, RpcError> {
    Err(not_built())
}

/// `backup`: copy every account's record (§FS-record.2.3).
pub async fn backup(_ctx: &Ctx, _req: BackupRequest) -> Result<FilesAnswer, RpcError> {
    Err(not_built())
}

/// `restore`: put a copy in place (§FS-record.2.3).
pub async fn restore(_ctx: &Ctx, _req: RestoreRequest) -> Result<FilesAnswer, RpcError> {
    Err(not_built())
}

/// `release-restore` (§FS-record.2.3).
pub async fn release_restore(
    _ctx: &Ctx,
    _account: &AccountHandle,
    _req: ReleaseRestoreRequest,
) -> Result<Done, RpcError> {
    Err(not_built())
}

/// `reload`: apply a changed configuration (§AR-rpc.2).
pub async fn reload(_ctx: &Ctx, _req: ReloadRequest) -> Result<ReloadAnswer, RpcError> {
    Err(not_built())
}
