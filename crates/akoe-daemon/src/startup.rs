//! Startup and recovery: take the home's lock, load the configuration, open
//! each account's store, run the ledger's recovery, start one actor per
//! account, and open the sockets last, so no client is answered from a state
//! recovery has not settled (§AR-overview.5, §AR-ledger.4).
//!
//! The lock comes first: a second `akoed` on a home a live one serves stops
//! before it opens any store, since one account's store has exactly one
//! writer and recovery settles only a daemon that stopped (§AR-overview.3,
//! §AR-overview.5.1). The lock is the kernel's, so a daemon that dies, even
//! by `SIGKILL`, leaves it free.
//!
//! Recovery never resubmits: an operation still `attempting` becomes
//! `unknown`, one still `admitted` becomes `rejected` (§FS-sending.9). Each
//! keeper starts without a lease and earns one (§FS-record.3.2). A store that
//! cannot be opened stops the start, naming its account, because its ledger
//! cannot be settled.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use akoe_config::{Config, Layout};
use akoe_model::network::Shape;
use akoe_net::lease::{Lease, MaxLeaseAge};
use akoe_rpc::SocketDir;
use akoe_store::{STORE_FILE, Store};

use crate::actor::{self, AccountCtx};
use crate::adapters;
use crate::clock::{DaemonClock, SystemClock};
use crate::daemon::Daemon;
use crate::kill::Kill;
use crate::log::Line;
use crate::send::follow_up::Following;
use crate::server::{self, Listeners};

/// The interval of a keeper's harmless exchange with its network, whose
/// double is its maximum lease age unless the account sets one
/// (§FS-record.3.7, §AR-networks.3).
pub const KEEPER_EXCHANGE: Duration = Duration::from_secs(60);

/// Where `akoed` finds its home and sockets, and what kills it.
#[derive(Debug, Clone)]
pub struct Settings {
    /// The home: `AKOE_HOME`, else `/var/lib/akoe` (§AR-testing.4.1).
    pub layout: Layout,
    /// The socket directory: `AKOE_SOCKET_DIR`, else `/run/akoe`.
    pub sockets: SocketDir,
    /// The kill switch (§AR-testing.5).
    pub kill: Kill,
}

impl Settings {
    /// The settings the environment gives; a kill point that is not one is
    /// refused.
    pub fn from_env() -> Result<Self, StartError> {
        Ok(Self {
            layout: Layout::from_env(),
            sockets: SocketDir::from_env(),
            kill: Kill::from_env().map_err(StartError::Kill)?,
        })
    }
}

/// The file in the home that a running `akoed` holds an exclusive lock on
/// (§AR-overview.5.1).
pub const LOCK_FILE: &str = "akoed.lock";

/// Why `akoed` did not start; each names no content (§FS-privacy.2.3).
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// `AKOE_KILL_AT` names no point.
    #[error("{0}")]
    Kill(String),
    /// Another `akoed` holds the home's lock.
    #[error("{0}: another akoed is running on this home")]
    Running(PathBuf),
    /// The home's lock could not be taken.
    #[error("{path}: the home cannot be locked: {why}")]
    Lock {
        /// The lock file.
        path: PathBuf,
        /// What went wrong.
        why: String,
    },
    /// The configuration is refused whole (§FS-privacy.2.3.1).
    #[error("the configuration is refused:\n{0}")]
    Config(#[from] akoe_config::ConfigError),
    /// An account's store did not open or recover.
    #[error("{account}: the store at {path} cannot be used: {why}")]
    Store {
        /// The account.
        account: String,
        /// The store's file.
        path: PathBuf,
        /// What went wrong.
        why: String,
    },
    /// A socket could not be opened.
    #[error("{0}")]
    Socket(#[from] server::BindError),
}

/// A started daemon: its state, and its sockets, open and not yet served.
pub struct Started {
    /// The shared state.
    pub daemon: Daemon,
    /// The three listeners.
    pub listeners: Listeners,
    /// The home's lock, held until the daemon is dropped.
    pub lock: HomeLock,
}

/// The home's lock, held for as long as the daemon runs.
#[derive(Debug)]
pub struct HomeLock {
    _file: File,
}

/// Takes the home's lock before anything else is read (§AR-overview.5.1); one
/// another `akoed` holds stops the start, naming the file.
pub fn lock_home(layout: &Layout) -> Result<HomeLock, StartError> {
    let path = layout.home().join(LOCK_FILE);
    let opened = std::fs::create_dir_all(layout.home()).and_then(|()| {
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
    });
    let file = opened.map_err(|e| StartError::Lock {
        path: path.clone(),
        why: e.to_string(),
    })?;
    match file.try_lock() {
        Ok(()) => Ok(HomeLock { _file: file }),
        Err(TryLockError::WouldBlock) => Err(StartError::Running(path)),
        Err(TryLockError::Error(e)) => Err(StartError::Lock {
            path,
            why: e.to_string(),
        }),
    }
}

/// Starts `akoed` (§AR-overview.5): every step but serving.
pub async fn start(settings: Settings) -> Result<Started, StartError> {
    let began = Instant::now();
    // First: a live daemon's stores are never opened, migrated or recovered.
    let lock = lock_home(&settings.layout)?;
    let clock: Arc<dyn DaemonClock> = Arc::new(SystemClock);
    let config = Config::load(&settings.layout)?;
    let (stop, watched) = tokio::sync::watch::channel(false);
    let mut running = Vec::new();
    for account in &config.accounts {
        let following = Following::default();
        let ctx = open_account(
            &settings.layout,
            &config,
            account,
            &clock,
            settings.kill,
            following,
        )?;
        running.push(actor::spawn(ctx, watched.clone()));
    }
    let daemon = Daemon::new(
        settings.layout,
        settings.sockets.clone(),
        clock,
        settings.kill,
        stop,
        config,
        running,
    );
    // Last: nothing is answered before every account has recovered.
    let listeners = server::bind_all(&settings.sockets)?;
    crate::send::follow_up::spawn_timer(daemon.clone());
    Line::new("ready")
        .count("accounts", daemon.accounts().len() as u64)
        .duration(began.elapsed())
        .info();
    Ok(Started {
        daemon,
        listeners,
        lock,
    })
}

impl StartError {
    /// Why an account did not open, without its name, as a request for it is
    /// told until a `reload` opens it (§AR-overview.5.1).
    pub fn why_unopened(&self) -> String {
        match self {
            Self::Store { path, why, .. } => {
                format!("the store at {} cannot be used: {why}", path.display())
            }
            other => other.to_string(),
        }
    }
}

/// Opens `account`'s store, runs its recovery and builds its actor's state;
/// `reload` starts an added account the same way. `following` is whether a
/// follow-up pass runs on the account, which a restarted account shares with
/// the actor before it (§AR-ledger.3.1).
pub fn open_account(
    layout: &Layout,
    config: &Config,
    account: &akoe_config::Account,
    clock: &Arc<dyn DaemonClock>,
    kill: Kill,
    following: Following,
) -> Result<AccountCtx, StartError> {
    let path = layout.record_dir(&account.name).join(STORE_FILE);
    let failed = |why: String| StartError::Store {
        account: account.name.to_string(),
        path: path.clone(),
        why,
    };
    let store = Store::open(&path).map_err(|e| failed(e.to_string()))?;
    let now = clock.now();
    let built = adapters::build(layout, account, now);
    let lease = built
        .facts
        .as_ref()
        .filter(|f| f.shape == Shape::Keeper)
        .map(|_| Lease::new(MaxLeaseAge(account.max_lease_age(KEEPER_EXCHANGE))));
    let mut ctx = AccountCtx {
        config: account.clone(),
        owner: config.owner_identities(account.network),
        store,
        adapters: built.set,
        facts: built.facts,
        missing: built.missing,
        lease,
        clock: Arc::clone(clock),
        kill,
        #[cfg(feature = "fake-network")]
        fake: built.fake,
        send: Default::default(),
        following,
        quota_noted: None,
        inbox: None,
    };
    let recovered =
        akoe_ledger::recover(&mut ctx.ledger(None), now).map_err(|e| failed(e.to_string()))?;
    for n in &recovered.unknown {
        Line::new("recovered")
            .account(&account.name)
            .op(*n)
            .outcome("unknown")
            .warn();
    }
    for n in &recovered.rejected {
        Line::new("recovered")
            .account(&account.name)
            .op(*n)
            .outcome("rejected")
            .info();
    }
    let mut started = Line::new("account started").account(&account.name);
    if ctx.missing.is_some() {
        started = started.outcome("no-adapter");
    }
    started.info();
    Ok(ctx)
}
