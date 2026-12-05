//! `akoe`: the command line for programs and people, and Akoe's own status row
//! (§FS-interfaces.4, §FS-interfaces.7, §AR-crates.1). A stub: it lands with
//! step 2 of §AR-crates.2, against a stub daemon.
//!
//! A client: `akoe-rpc` and the model only, which `tests/client_deps.rs`
//! asserts from `cargo metadata`. Its exits are `akoe_rpc::exit`'s, and the
//! rules behind them are the answers' own (`exit_code` on the answers, and
//! `akoe_rpc::ClientError::exit_code`), so it holds no rule of its own
//! (§AR-rpc.3).
