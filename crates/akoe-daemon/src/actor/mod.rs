//! One actor per account: a task that owns the account's store connection,
//! its adapter and, for a keeper, its lease, and does every read and write of
//! the account through its inbox (§AR-overview.3).
//!
//! A method runs in its connection's task and reaches the account through an
//! [`AccountHandle`]: [`AccountHandle::run`] runs a closure on the actor, alone
//! with the [`AccountCtx`], and [`AccountHandle::run_async`] an async one, such
//! as a read of the network whose observation is written in the same visit
//! (§AR-overview.4.1). Work that must not hold the account, such as an attempt
//! in flight, takes what it needs off the actor and comes back to record
//! (§AR-ledger.3). Accounts share nothing but the process: one actor stopping
//! leaves the others answering (§FS-interfaces.2.1). Every actor watches
//! `akoed`'s stop: it drops the visit it is in, such as a read of the network,
//! records each outcome it holds, and from then on runs only what finishes
//! without waiting, such as an attempt's record; a visit is run that far
//! before the stop is looked at, so one taken in just as the stop began is
//! not dropped unrun (§AR-ledger.3.1). A test build can note each visit as
//! it waits in the inbox ([`visits`], §AR-testing.5.1).

mod context;
pub mod visits;

pub use context::AccountCtx;
pub use visits::serving;

use std::future::Future;
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use akoe_model::{AccountName, Network};
use akoe_rpc::{ErrorCode, RpcError};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::daemon::RESTARTING;
use crate::log::Line;
use crate::send::follow_up::Following;

/// `akoed`'s stop as an actor watches it: true once the stop has begun.
pub type StopSignal = watch::Receiver<bool>;

/// A boxed future that may cross threads, borrowing for `'a`.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One visit to the actor: a job run alone with the account's state.
pub(crate) type Job = Box<dyn for<'a> FnOnce(&'a mut AccountCtx) -> BoxFuture<'a, ()> + Send>;

/// How many requests may wait in one account's inbox.
const INBOX: usize = 64;

/// A handle on one account's actor; clones reach the same actor.
#[derive(Clone)]
pub struct AccountHandle {
    name: AccountName,
    network: Network,
    tx: mpsc::Sender<Job>,
    stop: StopSignal,
}

impl std::fmt::Debug for AccountHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountHandle")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl AccountHandle {
    /// The account's name.
    pub fn name(&self) -> &AccountName {
        &self.name
    }

    /// Its network.
    pub fn network(&self) -> Network {
        self.network
    }

    /// Runs `f` on the actor, alone with the account's state, and returns its
    /// answer; one store transaction at a time, and nothing else meanwhile.
    pub async fn run<R, F>(&self, f: F) -> Result<R, RpcError>
    where
        F: FnOnce(&mut AccountCtx) -> R + Send + 'static,
        R: Send + 'static,
    {
        self.run_async(move |ctx: &mut AccountCtx| -> BoxFuture<'_, R> {
            let r = f(ctx);
            Box::pin(async move { r })
        })
        .await
    }

    /// Runs the async `f` on the actor, alone with the account's state until
    /// it finishes, such as a read of the network and the transaction that
    /// records it. Write it as `|ctx| Box::pin(async move { … })`.
    pub async fn run_async<R, F>(&self, f: F) -> Result<R, RpcError>
    where
        F: for<'a> FnOnce(&'a mut AccountCtx) -> BoxFuture<'a, R> + Send + 'static,
        R: Send + 'static,
    {
        let (answer, back) = oneshot::channel();
        let job: Job = Box::new(move |ctx: &mut AccountCtx| -> BoxFuture<'_, ()> {
            Box::pin(async move {
                let _ = answer.send(f(ctx).await);
            })
        });
        self.tx.send(job).await.map_err(|_| self.stopped())?;
        visits::queued(&self.name);
        back.await.map_err(|_| self.stopped())
    }

    /// A visit the actor dropped, or could not take: at `akoed`'s stop the
    /// account is out, as for a restart (§AR-overview.5.1); otherwise the
    /// actor ended, a defect.
    fn stopped(&self) -> RpcError {
        if *self.stop.borrow() {
            return RpcError::new(
                ErrorCode::Unavailable,
                format!("cannot vouch: {RESTARTING}"),
            );
        }
        RpcError::internal(format!("{}: the account's actor has stopped", self.name))
    }

    /// A handle that does not keep the actor running, for work that lives
    /// beside it, such as a keeper's session (§AR-overview.3).
    pub fn downgrade(&self) -> WeakHandle {
        WeakHandle {
            name: self.name.clone(),
            network: self.network,
            tx: self.tx.downgrade(),
            stop: self.stop.clone(),
        }
    }
}

/// A handle on an actor that lets it stop once every [`AccountHandle`] is
/// dropped.
#[derive(Clone)]
pub struct WeakHandle {
    name: AccountName,
    network: Network,
    tx: mpsc::WeakSender<Job>,
    stop: StopSignal,
}

impl WeakHandle {
    /// The account's handle, while its actor runs.
    pub fn upgrade(&self) -> Option<AccountHandle> {
        Some(AccountHandle {
            name: self.name.clone(),
            network: self.network,
            tx: self.tx.upgrade()?,
            stop: self.stop.clone(),
        })
    }

    /// The account's name.
    pub fn name(&self) -> &AccountName {
        &self.name
    }
}

/// A running actor: its handle, and its task, which ends once every handle is
/// dropped and its inbox is empty, after recording again any outcome whose
/// record did not commit, so a stop leaves recovery no known outcome to
/// settle `unknown` (§AR-ledger.3.1), and answers whether its record listed
/// anything for `attention` as it closed (§AR-rpc.2.4).
#[derive(Debug)]
pub struct Running {
    /// The handle requests go through.
    pub handle: AccountHandle,
    /// Whether a follow-up pass runs on the account, for the daemon to keep
    /// by its name across restarts (§AR-ledger.3.1).
    pub following: Following,
    task: JoinHandle<bool>,
}

impl Running {
    /// Lets the account go and waits for its actor to finish what it holds;
    /// the store closes with it.
    pub async fn stop(self) {
        let name = self.handle.name.clone();
        drop(self.handle);
        let _ = self.task.await;
        Line::new("actor stopped").account(&name).info();
    }

    /// As [`Self::stop`], waiting at most `limit`, and answers whether the
    /// record listed anything for `attention` as it closed (§AR-rpc.2.4): an
    /// actor something still holds after it, such as an attempt that has not
    /// ended, is handed back running, its store still open, for the caller to
    /// put back in place (§AR-overview.5.1).
    pub async fn stop_within(self, limit: Duration) -> Result<bool, Running> {
        let Running {
            handle,
            following,
            mut task,
        } = self;
        let name = handle.name.clone();
        let weak = handle.downgrade();
        drop(handle);
        let ended = match tokio::time::timeout(limit, &mut task).await {
            Ok(ended) => ended,
            Err(_) => {
                if let Some(handle) = weak.upgrade() {
                    Line::new("actor still busy").account(&name).warn();
                    return Err(Running {
                        handle,
                        following,
                        task,
                    });
                }
                task.await
            }
        };
        Line::new("actor stopped").account(&name).info();
        // An actor that ended without saying may have listed something.
        Ok(ended.unwrap_or(true))
    }
}

/// Starts the actor that owns `ctx` (§AR-overview.3), watching `akoed`'s stop.
pub fn spawn(mut ctx: AccountCtx, mut stop: StopSignal) -> Running {
    let keeps = ctx.adapters.keeper.is_some();
    let following = ctx.following.clone();
    let (tx, mut rx) = mpsc::channel::<Job>(INBOX);
    let handle = AccountHandle {
        name: ctx.config.name.clone(),
        network: ctx.config.network,
        tx,
        stop: stop.clone(),
    };
    ctx.inbox = Some(handle.downgrade());
    let task = tokio::spawn(async move {
        // The quota troubles follow the record's size (§AR-store.5.1).
        ctx.note_quota();
        let mut stopping = false;
        loop {
            let job = tokio::select! {
                biased;
                () = stop_begun(&mut stop), if !stopping => None,
                job = rx.recv() => match job {
                    Some(job) => Some(job),
                    None => break,
                },
            };
            let ran = match job {
                None => false,
                // Only what finishes without waiting, such as an attempt's record (§AR-ledger.3.1).
                Some(job) if stopping => {
                    once(job(&mut ctx).as_mut()).await;
                    true
                }
                Some(job) => serve(job(&mut ctx), &mut stop).await,
            };
            if !ran && !stopping {
                stopping = true;
                // At once, so nothing the actor would wait behind holds the record (§AR-ledger.3.1).
                crate::send::record_unrecorded(&mut ctx);
            }
            ctx.note_quota();
        }
        // An outcome held unrecorded is recorded before the store closes (§AR-ledger.3.1).
        crate::send::record_unrecorded(&mut ctx);
        crate::read::lists_anything(&mut ctx)
    });
    if keeps {
        // The session starts without a lease and earns one (§AR-overview.5).
        crate::read::keeper::start(handle.downgrade());
    }
    Running {
        handle,
        following,
        task,
    }
}

/// Runs a visit taken in before the stop began, and answers whether it
/// finished. It runs first as far as it goes without waiting, as one taken in
/// after the stop does, so a visit taken in just as the stop began, such as an
/// attempt's record, is never dropped unrun; the visit in flight after that,
/// a read of the network or a settle, is dropped once the stop begins
/// (§AR-ledger.3.1).
async fn serve(mut job: BoxFuture<'_, ()>, stop: &mut StopSignal) -> bool {
    if once(job.as_mut()).await {
        return true;
    }
    tokio::select! {
        biased;
        () = stop_begun(stop) => false,
        () = job => true,
    }
}

/// Resolves once `akoed`'s stop has begun, or its daemon is gone.
async fn stop_begun(stop: &mut StopSignal) {
    let _ = stop.wait_for(|s| *s).await;
}

/// Runs `job` as far as it goes without waiting, and answers whether it
/// finished; one that did not is dropped there by its owner.
async fn once(mut job: Pin<&mut (dyn Future<Output = ()> + Send + '_)>) -> bool {
    std::future::poll_fn(|cx| Poll::Ready(job.as_mut().poll(cx).is_ready())).await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// A visit that notes its first poll, then finishes or waits for good.
    fn noting(polled: &Arc<AtomicBool>, finishes: bool) -> BoxFuture<'static, ()> {
        let polled = Arc::clone(polled);
        Box::pin(async move {
            polled.store(true, Ordering::SeqCst);
            if !finishes {
                std::future::pending::<()>().await;
            }
        })
    }

    #[tokio::test]
    async fn a_visit_taken_in_as_the_stop_begins_runs_as_far_as_it_goes_without_waiting() {
        // §AR-ledger.3.1: an attempt's record the actor took in just as the stop began is
        // run, not dropped unpolled, so its outcome is recorded; one that waits is dropped.
        let (begun, mut stop) = watch::channel(false);
        begun.send_replace(true);
        let polled = Arc::new(AtomicBool::new(false));
        assert!(serve(noting(&polled, true), &mut stop).await);
        assert!(polled.load(Ordering::SeqCst));
        let polled = Arc::new(AtomicBool::new(false));
        assert!(!serve(noting(&polled, false), &mut stop).await);
        assert!(polled.load(Ordering::SeqCst), "as far as it goes");
    }
}
