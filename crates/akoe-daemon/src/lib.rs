//! `akoed`: the accounts, their actors, the lease and the sockets
//! (§AR-overview, §AR-crates.1). The daemon joins the other crates in step 3
//! of §AR-crates.2; so far it holds [`ledger_store`], the ledger's store over
//! the account's SQLite file.
//!
//! One actor per account owns its store and its adapter's capabilities, an
//! `akoe_net::AdapterSet`, and answers the three sockets with `akoe-rpc`'s
//! types (§AR-overview.2, §AR-overview.3). The `fake-network` feature lets an
//! account run on `akoe-net-fake` for the end-to-end tests (§AR-testing.4), and
//! `fault-injection` adds the kill points of §AR-testing.5; a release build
//! has neither.

pub mod ledger_store;
