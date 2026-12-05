//! `akoe-forge`: maps ephor's forge protocol onto Akoe's sockets and adds
//! nothing of its own (§AR-forge, §AR-crates.1). A stub: it lands with step 2
//! of §AR-crates.2, against a stub daemon.
//!
//! A client: `akoe-rpc` and the model only, never a store, an adapter or a
//! network library, which `akoe-cli`'s `tests/client_deps.rs` asserts. Its
//! notes are built with `akoe_model::diagnosis::{line, refused_note,
//! settle_refused_line}` and its exits are `akoe_rpc::exit`'s (§AR-forge.1).
