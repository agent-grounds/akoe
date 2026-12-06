//! The person's commands, answered on `admin.sock` alone (§AR-overview.2,
//! §AR-rpc.2, §FS-interfaces.7).
//!
//! An account's command runs on its actor ([`crate::actor::AccountHandle::run`]), in one
//! store transaction: `retire` and `purge` ([`units`]), `resolve`, `ack-gap`,
//! `reset-identity` and `release-restore` ([`record`]). `retire` and `purge`
//! arrive with their row key already resolved to a [`crate::dispatch::UnitRef`]
//! (§AR-rpc.2.2). `backup` and `restore` are the daemon's ([`copies`]), and so
//! is `reload` ([`reload`]), which starts, stops and restarts actors while
//! every other account keeps answering. `pair` asks its questions on its own
//! connection through
//! [`crate::server::PairIo`] (§AR-rpc.1.1); this build pairs mail by app
//! password alone ([`pair`]).
//!
//! What changes the set of actors (`reload`, `restore`, a pairing's new
//! configuration) holds one lock, so two of them never interleave, and
//! `backup` waits for it, so it never misses an account out for a restart. A
//! restart waits a bounded time for an actor ([`RESTART_WAIT`]), and `pair`
//! holds no account while it waits on its person, so nothing waits on a
//! person or an attempt that does not end (§AR-overview.5.1). Each
//! answer names what it did; a refusal changes nothing (§AR-rpc.3). No log
//! line carries a secret, a path's content or a message (§FS-privacy.2.3).

mod copies;
mod pair;
mod record;
mod reload;
mod units;

pub use copies::{backup, copy_path, restore};
pub use pair::pair;
pub use record::{ack_gap, release_restore, reset_identity, resolve};
pub use reload::reload;
pub use units::{purge, retire};

use std::time::Duration;

use akoe_rpc::{ErrorCode, RpcError};
use akoe_store::StoreError;
use tokio::sync::Mutex;

/// How long `reload` and `restore` wait for an account's actor to finish what
/// it holds before they leave it running as it was (§AR-overview.5.1).
pub const RESTART_WAIT: Duration = Duration::from_secs(60);

/// The variable a fault-injection build reads that wait from, in
/// milliseconds, so a test need not wait a minute (§AR-testing.5).
pub const RESTART_WAIT_ENV: &str = "AKOE_RESTART_WAIT_MS";

/// The wait: [`RESTART_WAIT`], or what a fault-injection build is told.
fn restart_wait() -> Duration {
    #[cfg(feature = "fault-injection")]
    if let Some(ms) = std::env::var(RESTART_WAIT_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|ms| *ms > 0)
    {
        return Duration::from_millis(ms);
    }
    RESTART_WAIT
}

/// The defect a restart that waited out [`restart_wait`] answers for
/// `account`, which runs on as it was; `what` is `restarted` or `restored`.
fn still_busy(account: &akoe_model::AccountName, what: &str) -> String {
    format!(
        "{account}: its actor was still busy after {} seconds; it runs on as it was, not {what}",
        restart_wait().as_secs()
    )
}

/// Held by whatever changes the set of actors or the configuration in place:
/// `reload`, `restore`, and a pairing's new account.
static RESHAPE: Mutex<()> = Mutex::const_new(());

/// A refusal: nothing was changed (§AR-rpc.3).
fn refused(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorCode::Refused, message)
}

/// A store that failed under a person's command: a defect or a disk, never
/// the person's (§AR-rpc.3). The store's errors name no content.
fn store_failed(e: StoreError) -> RpcError {
    RpcError::internal(e.to_string())
}
