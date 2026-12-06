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
//!
//! Whether a pass runs is kept by the account's name, in [`Following`], not
//! on its actor, so the actor a `reload` or `restore` starts again shares it:
//! its pass is deferred while the pass of the actor before it still has a
//! follow-up on the network, and two never try one filing at once. That pass
//! starts no follow-up once its actor has stopped (§AR-ledger.3.1).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use akoe_ledger::follow_up::{self, Pending};
use akoe_model::AccountName;
use akoe_net::Sender;
use akoe_rpc::RpcError;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::actor::{AccountCtx, Running, WeakHandle};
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
        let Ok(Some((pending, mut sender, turn))) = visit(account, begin).await else {
            return;
        };
        let began = Instant::now();
        let (mut done, mut left) = (0u64, 0u64);
        for p in pending {
            // A round that ran a period, or whose actor stopped, leaves the rest to the next pass.
            let going = began.elapsed() < every && account.upgrade().is_some();
            if going && sender.follow_up(&p.follow_up).await.is_ok() {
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
        let again = turn.end();
        Line::new("follow-up pass")
            .account(account.name())
            .count("done", done)
            .count("pending", left)
            .info();
        // A round that left any pending leaves what was owed meanwhile to the timer.
        if !again || left > 0 {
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

/// The pending follow-ups, a sender to do them with, and the pass's turn;
/// none when nothing is owed, the sender cannot be shared, or a pass is
/// already running on the account, under this actor or the one before it,
/// which is then told to go round again.
fn begin(ctx: &mut AccountCtx) -> Option<(Vec<Pending>, Box<dyn Sender>, Turn)> {
    let following = ctx.following.clone();
    let mut state = following.lock();
    if state.running {
        state.again = true;
        Line::new("follow-up pass deferred")
            .account(ctx.name())
            .info();
        return None;
    }
    let sender = ctx.adapters.sender.as_ref()?.share()?;
    let pending = follow_up::pending(&mut ctx.ledger(None)).ok()?;
    if pending.is_empty() {
        return None;
    }
    state.running = true;
    drop(state);
    Some((pending, sender, Turn(Some(following))))
}

/// Whether a follow-up pass runs on one account, kept by the daemon under the
/// account's name rather than on its actor, so every actor the account has
/// had shares it: a restart never lets a second pass run beside one still
/// waiting on the network (§AR-ledger.3.1). Clones share it.
#[derive(Debug, Clone, Default)]
pub struct Following(Arc<Mutex<Passing>>);

#[derive(Debug, Default)]
struct Passing {
    /// Whether a pass is running.
    running: bool,
    /// Whether follow-ups were owed while it ran, so it goes round again.
    again: bool,
}

impl Following {
    fn lock(&self) -> MutexGuard<'_, Passing> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets the running pass go, and answers whether follow-ups were owed
    /// while it ran, in one step, so none asked for meanwhile is lost.
    fn release(&self) -> bool {
        let mut state = self.lock();
        state.running = false;
        std::mem::take(&mut state.again)
    }
}

/// Every account's [`Following`], by name, which the daemon keeps for as
/// long as it runs, so an actor a `reload` or `restore` starts shares the one
/// of the actor before it, and the account's pass never runs beside a pass
/// that actor left waiting on the network (§AR-ledger.3.1).
#[derive(Debug, Default)]
pub struct Passes(Mutex<HashMap<AccountName, Following>>);

impl Passes {
    /// The [`Following`] of each actor in `running`, as `akoed` starts them.
    pub fn of(running: &[Running]) -> Self {
        let all = running
            .iter()
            .map(|r| (r.handle.name().clone(), r.following.clone()));
        Self(Mutex::new(all.collect()))
    }

    /// The account `name`'s, a new one for an account it has none of yet.
    pub fn account(&self, name: &AccountName) -> Following {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.entry(name.clone()).or_default().clone()
    }
}

/// A running pass's hold on its account's [`Following`]: let go when its
/// round ends, and when the pass ends otherwise, as a task that panicked
/// does, so the account is never left marked with a pass that is not running.
#[derive(Debug)]
struct Turn(Option<Following>);

impl Turn {
    /// Ends the round, off the actor, and answers whether follow-ups were
    /// owed while it ran.
    fn end(mut self) -> bool {
        self.0.take().is_some_and(|f| f.release())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f.release();
        }
    }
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
