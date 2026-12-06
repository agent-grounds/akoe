//! What every request shares: the configuration, the accounts' actors in the
//! configuration's order, the home, and the clocks (§AR-overview.1,
//! §AR-overview.3).
//!
//! A request names an account and is routed to that account's actor; a
//! provider name in a row key is resolved through the sources of Akoe's own
//! configuration (§AR-rpc.2.2). An unknown account is `not-found` of
//! `account`, an unknown provider `not-found` of `source` (§AR-rpc.1).

use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use akoe_config::{Config, Layout, Source};
use akoe_model::{AccountName, ProviderName};
use akoe_rpc::{NotFoundOf, RpcError, SocketDir};

use crate::actor::{AccountHandle, Running};
use crate::clock::DaemonClock;
use crate::kill::Kill;

/// The daemon's shared state; clones share it.
#[derive(Clone)]
pub struct Daemon(Arc<Inner>);

struct Inner {
    layout: Layout,
    sockets: SocketDir,
    clock: Arc<dyn DaemonClock>,
    kill: Kill,
    state: RwLock<State>,
}

struct State {
    config: Arc<Config>,
    accounts: Vec<Running>,
}

impl Daemon {
    /// The daemon of `config`, with its accounts' actors in its order.
    pub(crate) fn new(
        layout: Layout,
        sockets: SocketDir,
        clock: Arc<dyn DaemonClock>,
        kill: Kill,
        config: Config,
        accounts: Vec<Running>,
    ) -> Self {
        Self(Arc::new(Inner {
            layout,
            sockets,
            clock,
            kill,
            state: RwLock::new(State {
                config: Arc::new(config),
                accounts,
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

    /// The actor of the account `name`.
    pub fn account(&self, name: &AccountName) -> Result<AccountHandle, RpcError> {
        self.state()
            .accounts
            .iter()
            .find(|r| r.handle.name() == name)
            .map(|r| r.handle.clone())
            .ok_or_else(|| RpcError::not_found(NotFoundOf::Account, name))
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

    /// Puts a new configuration and set of actors in place, as `reload` does,
    /// and hands back the actors it replaced for the caller to stop.
    pub fn replace(&self, config: Config, accounts: Vec<Running>) -> Vec<Running> {
        let mut state = self.0.state.write().unwrap_or_else(PoisonError::into_inner);
        state.config = Arc::new(config);
        std::mem::replace(&mut state.accounts, accounts)
    }

    /// Takes out the actors of `names`, leaving every other account
    /// answering, for `reload` and `restore` to stop them; a name with no
    /// actor is passed over.
    pub fn take(&self, names: &[AccountName]) -> Vec<Running> {
        let mut state = self.0.state.write().unwrap_or_else(PoisonError::into_inner);
        let (taken, kept) = std::mem::take(&mut state.accounts)
            .into_iter()
            .partition(|r| names.contains(r.handle.name()));
        state.accounts = kept;
        taken
    }

    /// Puts `config` in place, with `started` beside the actors still in
    /// place, in the configuration's order; hands back every actor the
    /// configuration no longer names, for the caller to stop.
    pub fn install(&self, config: Config, started: Vec<Running>) -> Vec<Running> {
        let mut state = self.0.state.write().unwrap_or_else(PoisonError::into_inner);
        let mut pool: Vec<Running> = std::mem::take(&mut state.accounts);
        pool.extend(started);
        let mut ordered = Vec::with_capacity(config.accounts.len());
        for account in &config.accounts {
            if let Some(i) = pool.iter().position(|r| r.handle.name() == &account.name) {
                ordered.push(pool.swap_remove(i));
            }
        }
        state.accounts = ordered;
        state.config = Arc::new(config);
        pool
    }

    /// Takes every actor out, for shutdown.
    pub(crate) fn take_accounts(&self) -> Vec<Running> {
        let mut state = self.0.state.write().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut state.accounts)
    }
}
