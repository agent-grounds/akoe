//! What every request shares: the configuration, the accounts' actors in the
//! configuration's order, the home, and the clocks (§AR-overview.1,
//! §AR-overview.3).
//!
//! A request names an account and is routed to that account's actor; a
//! provider name in a row key is resolved through the sources of Akoe's own
//! configuration (§AR-rpc.2.2). An unknown account is `not-found` of
//! `account`, an unknown provider `not-found` of `source` (§AR-rpc.1). An
//! account taken out for `reload` or `restore` to restart is `unavailable`,
//! restarting, until the configuration is put back in place, and so is every
//! account once `akoed`'s stop takes them out; one whose
//! store did not open again is `unavailable`, naming why, until a later
//! `reload` opens it: with no ledger to look in, it can refuse nothing, so a
//! reply to it is never read as nothing sent (§AR-overview.5.1, §AR-rpc.3).
//! Once the stop has begun, nothing changes the set of actors: a `reload`,
//! `restore`, pairing or `backup` that reaches its turn then is `unavailable`,
//! and one under way puts no actor in place (§AR-overview.5.1).

use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use akoe_config::{Config, Layout, Source};
use akoe_model::{AccountName, ProviderName, Timestamp};
use akoe_rpc::{ErrorCode, NotFoundOf, RpcError, SocketDir};

use tokio::sync::watch;

use crate::actor::{AccountHandle, Running, StopSignal};
use crate::clock::DaemonClock;
use crate::kill::Kill;
use crate::send::follow_up::{Following, Passes};

/// The daemon's shared state; clones share it.
#[derive(Clone)]
pub struct Daemon(Arc<Inner>);

struct Inner {
    layout: Layout,
    sockets: SocketDir,
    clock: Arc<dyn DaemonClock>,
    kill: Kill,
    /// `akoed`'s stop, which every actor watches (§AR-ledger.3.1).
    stop: watch::Sender<bool>,
    state: RwLock<State>,
    /// Whether a follow-up pass runs, by account (§AR-ledger.3.1).
    following: Passes,
}

struct State {
    config: Arc<Config>,
    accounts: Vec<Running>,
    /// The accounts taken out and not yet put back.
    out: Vec<AccountName>,
    /// Whether `akoed`'s stop has begun; it never ends.
    stopping: bool,
    /// The accounts the configuration names whose store did not open.
    unopened: Vec<Unopened>,
    /// When an item last joined or left `attention`'s list at a time no
    /// record keeps: an account whose store did not open was opened or
    /// dropped, or an account with items was dropped or added (§AR-rpc.2.4).
    moved_at: Option<Timestamp>,
}

/// Why an account out for its restart cannot answer, without its name
/// (§AR-overview.5.1).
pub const RESTARTING: &str = "the account is restarting; ask again";

/// An account the configuration names whose store did not open again at a
/// `reload` or a `restore`. It stays declared, with no actor, until a later
/// `reload` opens it: every request for it is `unavailable` naming why, and
/// every view that lists the accounts lists it (§AR-overview.5.1).
#[derive(Debug, Clone)]
pub struct Unopened {
    /// The account as the configuration declares it.
    pub account: akoe_config::Account,
    /// Why its store did not open, without the account's name.
    pub why: String,
    /// When it first did not open; a `reload` that fails to open it again
    /// keeps it, since nothing joined the list (§AR-rpc.2.4).
    pub since: Timestamp,
}

impl Unopened {
    /// What a request for the account is answered.
    fn unavailable(&self) -> RpcError {
        RpcError::new(
            ErrorCode::Unavailable,
            format!("cannot vouch: {}; akoe reload opens it again", self.why),
        )
    }
}

/// One account the configuration names, as it stands at a view's visit: its
/// actor, or why it has none.
pub enum Seat {
    /// Its actor runs; the handle is for this visit alone.
    Open(AccountHandle),
    /// Its store did not open.
    Unopened(Box<Unopened>),
    /// It is out for a restart by `reload` or `restore`, or for `akoed`'s
    /// stop, as the configuration declares it; every view still lists it
    /// (§AR-overview.5.1).
    Out(Box<akoe_config::Account>),
}

/// The actor of the account `name` in `state`, as [`Daemon::account`]
/// answers it.
fn account_in(state: &State, name: &AccountName) -> Result<AccountHandle, RpcError> {
    if let Some(r) = state.accounts.iter().find(|r| r.handle.name() == name) {
        return Ok(r.handle.clone());
    }
    if state.out.contains(name) {
        return Err(RpcError::new(
            ErrorCode::Unavailable,
            format!("cannot vouch: {RESTARTING}"),
        ));
    }
    if let Some(u) = state.unopened.iter().find(|u| &u.account.name == name) {
        return Err(u.unavailable());
    }
    Err(RpcError::not_found(NotFoundOf::Account, name))
}

/// What a `reload`, `restore`, pairing or `backup` is answered once
/// `akoed`'s stop has begun; `done` says what it did before.
pub fn stopping(done: &str) -> RpcError {
    RpcError::new(ErrorCode::Unavailable, format!("akoed is stopping; {done}"))
}

impl Daemon {
    /// The daemon of `config`, with its accounts' actors in its order, each
    /// watching `stop`.
    pub(crate) fn new(
        layout: Layout,
        sockets: SocketDir,
        clock: Arc<dyn DaemonClock>,
        kill: Kill,
        stop: watch::Sender<bool>,
        config: Config,
        accounts: Vec<Running>,
    ) -> Self {
        Self(Arc::new(Inner {
            layout,
            sockets,
            clock,
            kill,
            stop,
            following: Passes::of(&accounts),
            state: RwLock::new(State {
                config: Arc::new(config),
                accounts,
                out: Vec::new(),
                stopping: false,
                unopened: Vec::new(),
                moved_at: None,
            }),
        }))
    }

    fn state(&self) -> RwLockReadGuard<'_, State> {
        self.0.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// The home's layout (§FS-privacy.2.1).
    pub fn layout(&self) -> &Layout {
        &self.0.layout
    }

    /// The socket directory (§AR-overview.2).
    pub fn sockets(&self) -> &SocketDir {
        &self.0.sockets
    }

    /// The clocks.
    pub fn clock(&self) -> &Arc<dyn DaemonClock> {
        &self.0.clock
    }

    /// The kill switch (§AR-testing.5).
    pub fn kill(&self) -> Kill {
        self.0.kill
    }

    /// `akoed`'s stop, for an actor started now to watch.
    pub fn stop_signal(&self) -> StopSignal {
        self.0.stop.subscribe()
    }

    /// Whether a follow-up pass runs on `name`, shared by every actor it has had (§AR-ledger.3.1).
    pub fn following(&self, name: &AccountName) -> Following {
        self.0.following.account(name)
    }

    /// The configuration now.
    pub fn config(&self) -> Arc<Config> {
        Arc::clone(&self.state().config)
    }

    /// Every account's handle, in the configuration's order.
    pub fn accounts(&self) -> Vec<AccountHandle> {
        self.state()
            .accounts
            .iter()
            .map(|r| r.handle.clone())
            .collect()
    }

    /// Every account's handle, as [`Self::accounts`], for what changes or
    /// copies the set of actors; `unavailable` once the stop has begun, which
    /// takes every one out (§AR-overview.5.1).
    pub fn in_place(&self) -> Result<Vec<AccountHandle>, RpcError> {
        let state = self.state();
        if state.stopping {
            return Err(stopping("nothing changed"));
        }
        Ok(state.accounts.iter().map(|r| r.handle.clone()).collect())
    }

    /// The name of every account the configuration names, in its order. A
    /// view reaches each at its own visit, with [`Self::seat`], so it holds
    /// no account's actor while it waits on another, and a restart of one
    /// never waits on a view of the others (§AR-overview.5.1).
    pub fn names(&self) -> Vec<AccountName> {
        let state = self.state();
        state
            .config
            .accounts
            .iter()
            .map(|a| a.name.clone())
            .collect()
    }

    /// The account `name` as it stands now: its actor, why its store did not
    /// open, or that it is out for a restart or `akoed`'s stop; none once the
    /// configuration no longer names it.
    pub fn seat(&self, name: &AccountName) -> Option<Seat> {
        let state = self.state();
        let account = state.config.account(name)?;
        Some(
            if let Some(r) = state.accounts.iter().find(|r| r.handle.name() == name) {
                Seat::Open(r.handle.clone())
            } else if let Some(u) = state.unopened.iter().find(|u| &u.account.name == name) {
                Seat::Unopened(Box::new(u.clone()))
            } else {
                // Out for a restart or for akoed's stop: never left out of a view.
                Seat::Out(Box::new(account.clone()))
            },
        )
    }

    /// The accounts whose store did not open, in the configuration's order.
    pub fn unopened(&self) -> Vec<Unopened> {
        self.state().unopened.clone()
    }

    /// The actor of the account `name`; one out for a restart is unavailable
    /// now, and is asked again, and one whose store did not open is
    /// unavailable until a `reload` opens it.
    pub fn account(&self, name: &AccountName) -> Result<AccountHandle, RpcError> {
        account_in(&self.state(), name)
    }

    /// The actor of the account `name`, for what changes the account in
    /// place, such as a pairing: as [`Self::account`], but `unavailable`,
    /// `akoed is stopping; nothing changed`, once the stop has begun, which
    /// takes every account out for good rather than for a restart
    /// (§AR-overview.5.1).
    pub fn to_change(&self, name: &AccountName) -> Result<AccountHandle, RpcError> {
        let state = self.state();
        if state.stopping {
            return Err(stopping("nothing changed"));
        }
        account_in(&state, name)
    }

    /// The account and source a provider name is, from Akoe's own
    /// configuration (§AR-rpc.2.2).
    pub fn source(&self, provider: &ProviderName) -> Result<(AccountHandle, Source), RpcError> {
        let config = self.config();
        let (account, source) = config
            .source_by_provider(provider)
            .ok_or_else(|| RpcError::not_found(NotFoundOf::Source, provider))?;
        Ok((self.account(&account.name)?, source.clone()))
    }

    /// Takes out the actors of `names`, leaving every other account
    /// answering, for `reload` and `restore` to stop them; each is restarting
    /// until [`Self::install`]. A name with no actor is passed over. Once the
    /// stop has begun it takes none, and is `unavailable`.
    pub fn take(&self, names: &[AccountName]) -> Result<Vec<Running>, RpcError> {
        let mut state = self.0.state.write().unwrap_or_else(PoisonError::into_inner);
        if state.stopping {
            return Err(stopping("nothing changed"));
        }
        let (taken, kept): (Vec<Running>, Vec<Running>) = std::mem::take(&mut state.accounts)
            .into_iter()
            .partition(|r| names.contains(r.handle.name()));
        state.accounts = kept;
        state
            .out
            .extend(taken.iter().map(|r| r.handle.name().clone()));
        Ok(taken)
    }

    /// Puts `config` in place, with `started` beside the actors still in
    /// place, in the configuration's order, and `unopened` the accounts whose
    /// store did not open just now; an account named before as not open, and
    /// still with no actor, stays so, from when it first did not open, and one
    /// that opened or left the configuration takes its item off the list now
    /// (§AR-rpc.2.4); `moved` says an item joined or left otherwise, as with
    /// an account added or dropped whose record lists any, and moves the
    /// list's time with the change itself. Hands back every actor the
    /// configuration no longer names, for the caller to stop. Once the stop
    /// has begun it puts nothing in place, every account staying out, and
    /// hands `started` back as the error, each actor already stopping
    /// (§AR-overview.5.1).
    pub fn install(
        &self,
        config: Config,
        started: Vec<Running>,
        unopened: Vec<Unopened>,
        moved: bool,
    ) -> Result<Vec<Running>, Vec<Running>> {
        let mut state = self.0.state.write().unwrap_or_else(PoisonError::into_inner);
        if state.stopping {
            return Err(started);
        }
        let mut pool: Vec<Running> = std::mem::take(&mut state.accounts);
        pool.extend(started);
        let mut ordered = Vec::with_capacity(config.accounts.len());
        let mut closed = Vec::new();
        let before = std::mem::take(&mut state.unopened);
        let was = |name: &AccountName| before.iter().find(|u| &u.account.name == name);
        for account in &config.accounts {
            if let Some(i) = pool.iter().position(|r| r.handle.name() == &account.name) {
                ordered.push(pool.swap_remove(i));
            } else if let Some(u) = unopened.iter().find(|u| u.account.name == account.name) {
                // Not opening again changes why, and lists nothing new.
                closed.push(Unopened {
                    account: account.clone(),
                    why: u.why.clone(),
                    since: was(&account.name).map_or(u.since, |b| b.since),
                });
            } else if let Some(b) = was(&account.name) {
                closed.push(Unopened {
                    account: account.clone(),
                    ..b.clone()
                });
            }
        }
        if moved
            || before
                .iter()
                .any(|b| !closed.iter().any(|c| c.account.name == b.account.name))
        {
            state.moved_at = Some(self.0.clock.now());
        }
        state.accounts = ordered;
        state.unopened = closed;
        state.config = Arc::new(config);
        state.out.clear();
        Ok(pool)
    }

    /// When an item last joined or left `attention`'s list at a time no
    /// record keeps.
    pub fn moved_at(&self) -> Option<Timestamp> {
        self.state().moved_at
    }

    /// Begins `akoed`'s stop: tells every actor, whether in place or held by
    /// a `reload` or `restore` under way, and takes every one in place out;
    /// each is out, as for a restart, while a request already taken in still
    /// runs, and nothing puts one back (§AR-overview.5.1, §AR-ledger.3.1).
    pub(crate) fn take_accounts(&self) -> Vec<Running> {
        let mut state = self.0.state.write().unwrap_or_else(PoisonError::into_inner);
        state.stopping = true;
        self.0.stop.send_replace(true);
        let taken = std::mem::take(&mut state.accounts);
        state
            .out
            .extend(taken.iter().map(|r| r.handle.name().clone()));
        taken
    }
}
