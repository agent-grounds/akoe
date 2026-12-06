//! The follow-up pass: the work an accepted operation owes the network after
//! its acceptance, a Sent filing or a Gmail label, tried until it succeeds and
//! never a second submission (§AR-ledger.3, §FS-sending.11).
//!
//! A pass reads the pending follow-ups on the actor, does each with a shared
//! sender off it, and marks each one that finished done back on it. The mail
//! adapter's Sent filing searches Sent for the operation's `Message-ID` before
//! it appends, so a filing whose `APPEND` may have been stored is not filed
//! twice. One pass runs per account at a time. A pass runs right after an
//! acceptance, once at start for what an earlier run left pending, and then on
//! a timer over every account the daemon holds, each account's pass on a task
//! of its own, so a network that keeps one pass waiting holds back no other
//! account's. A pass holds the account's actor only for its visits, never
//! while a follow-up waits on the network, so a restart of the account never
//! waits on it; it starts no follow-up once it has run a period, and goes
//! round again for follow-ups owed meanwhile only after a round in which each
//! one it tried finished (§AR-ledger.3.1, §AR-overview.5.1).

use std::time::Duration;

use akoe_ledger::follow_up::{self, Pending};
use akoe_net::Sender;
use akoe_rpc::RpcError;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::actor::{AccountCtx, WeakHandle};
use crate::daemon::Daemon;
use crate::log::Line;

/// How long the timer waits between passes.
pub const EVERY: Duration = Duration::from_secs(60);

/// The variable a fault-injection build reads the timer's period from, in
/// milliseconds, so a test need not wait a minute (§AR-testing.5).
pub const EVERY_ENV: &str = "AKOE_FOLLOW_UP_EVERY_MS";

/// Starts a pass on the account off the actor, as an acceptance does.
pub(crate) fn soon(ctx: &AccountCtx) {
    let Some(account) = ctx.inbox.clone() else {
        return;
    };
    tokio::spawn(async move { pass(&account).await });
}

/// Starts the timer: a pass over every account now, and again every period,
/// each account's on a task of its own, so one account's network that keeps
/// its pass waiting delays no other's (§AR-ledger.3.1).
pub fn spawn_timer(daemon: Daemon) -> JoinHandle<()> {
    let every = period();
    tokio::spawn(async move {
        loop {
            for account in daemon.accounts() {
                let account = account.downgrade();
                tokio::spawn(async move { pass(&account).await });
            }
            tokio::time::sleep(every).await;
        }
    })
}

/// One pass over the account's pending follow-ups, after recording again
/// any outcome whose record did not commit; one already running is told to
/// go round again instead. It reaches the account at each visit and holds
/// nothing of it between them (§AR-overview.5.1).
pub async fn pass(account: &WeakHandle) {
    let every = period();
    let _ = visit(account, super::attempt::record_unrecorded).await;
    loop {
        let Ok(Some((pending, mut sender))) = visit(account, begin).await else {
            return;
        };
        let began = Instant::now();
        let (mut done, mut left) = (0u64, 0u64);
        for p in pending {
            // A round that ran a period leaves the rest to the next pass.
            if began.elapsed() < every && sender.follow_up(&p.follow_up).await.is_ok() {
                let id = p.id;
                let marked = visit(account, move |ctx| {
                    let now = ctx.now();
                    follow_up::done(&mut ctx.ledger(None), id, now)
                })
                .await;
                if matches!(marked, Ok(Ok(()))) {
                    done += 1;
                    continue;
                }
            }
            left += 1;
        }
        Line::new("follow-up pass")
            .account(account.name())
            .count("done", done)
            .count("pending", left)
            .info();
        let again = visit(account, |ctx| {
            ctx.send.following = false;
            std::mem::take(&mut ctx.send.again)
        })
        .await;
        // A round that left any pending leaves what was owed meanwhile to the timer.
        if again != Ok(true) || left > 0 {
            return;
        }
    }
}

/// Runs `f` on the account's actor, while it runs.
async fn visit<R, F>(account: &WeakHandle, f: F) -> Result<R, RpcError>
where
    F: FnOnce(&mut AccountCtx) -> R + Send + 'static,
    R: Send + 'static,
{
    let Some(handle) = account.upgrade() else {
        return Err(RpcError::internal(format!(
            "{}: the account's actor has stopped",
            account.name()
        )));
    };
    handle.run(f).await
}

/// The pending follow-ups and a sender to do them with; none when nothing is
/// owed, the sender cannot be shared, or a pass is already running.
fn begin(ctx: &mut AccountCtx) -> Option<(Vec<Pending>, Box<dyn Sender>)> {
    if ctx.send.following {
        ctx.send.again = true;
        return None;
    }
    let sender = ctx.adapters.sender.as_ref()?.share()?;
    let pending = follow_up::pending(&mut ctx.ledger(None)).ok()?;
    if pending.is_empty() {
        return None;
    }
    ctx.send.following = true;
    Some((pending, sender))
}

/// The timer's period: [`EVERY`], or what a fault-injection build is told.
fn period() -> Duration {
    #[cfg(feature = "fault-injection")]
    if let Some(ms) = std::env::var(EVERY_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|ms| *ms > 0)
    {
        return Duration::from_millis(ms);
    }
    EVERY
}
