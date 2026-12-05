//! Admission, the attempt protocol, recovery and the generation
//! (§AR-ledger, §AR-crates.1). A stub: the ledger lands with step 2 of
//! §AR-crates.2, first on in-memory fakes.
//!
//! It holds `akoe_net::Sender` only through the trait, renders inside the
//! admission transaction, commits `attempting` before the one submission and
//! records its answer in one transaction (§AR-ledger.3); recovery never
//! resubmits (§AR-ledger.4). The state rules it follows are the model's:
//! `akoe_model::OperationState::{can_become, recovered, lookup}`, and its
//! refusals are `akoe_model::diagnosis::Refusal`. Its tests run on
//! `akoe-net-fake`.
