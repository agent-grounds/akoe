//! `akoed`: the accounts, their actors, the lease and the sockets
//! (§AR-overview, §AR-crates.1).
//!
//! [`startup::start`] loads the configuration, opens each account's store,
//! runs the ledger's recovery, starts one actor per account and opens the
//! three sockets last (§AR-overview.5); [`server::serve`] answers them until
//! the daemon is stopped. Each request is routed by [`dispatch`] to its
//! account's actor ([`actor`], §AR-overview.3) and on to its method in
//! [`read`], [`send`] or [`admin`]. [`ledger_store`] is the ledger's store
//! over the account's SQLite file. An account's adapter is chosen by its
//! network ([`adapters`]); [`log`] keeps content out of every line
//! (§AR-overview.6), and [`kill`] holds the kill points (§AR-testing.5).
//!
//! The `fake-network` feature lets an account run on `akoe-net-fake` for the
//! end-to-end tests (§AR-testing.4), and `fault-injection` adds the kill
//! points; a release build has neither.

pub mod actor;
pub mod adapters;
pub mod admin;
pub mod clock;
pub mod daemon;
pub mod dispatch;
pub mod kill;
pub mod ledger_store;
pub mod log;
pub mod read;
pub mod send;
pub mod server;
pub mod startup;
mod stub;

/// The test features this `akoed` was built with, which `akoed --version`
/// prints so a test, or an install check, can tell (§AR-testing.5).
pub fn features() -> Vec<&'static str> {
    let mut f = Vec::new();
    if cfg!(feature = "fake-network") {
        f.push("fake-network");
    }
    if cfg!(feature = "fault-injection") {
        f.push("fault-injection");
    }
    f
}
