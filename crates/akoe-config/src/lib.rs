//! The configuration files, their validation, the source blocks and the
//! printer's other proposals (§AR-crates.1, §AR-forge.5, §FS-interfaces.2.3).
//! A stub: the files land with step 2 of §AR-crates.2.
//!
//! It builds each account's `akoe_model::Scope` and senders from the files,
//! and the status.json blocks `config-sources` prints, byte-identical across
//! unrelated changes. It reads no store: `akoed` adds the rooms seen
//! (§AR-crates.1). An account's adapter is chosen here, mail or, under the
//! daemon's `fake-network` feature, the scripted network (§AR-testing.4).
