//! One SQLite file per account: the schema, migrations and every query, its
//! tables split into record and cache (§AR-store, §AR-crates.1). A stub: the
//! schema lands with step 2 of §AR-crates.2.
//!
//! It depends on the model alone, so the types it shares with the adapters
//! live there: `akoe_model::message` for what an adapter observed and
//! `akoe_model::mail::MailIndexRow` for the mail index (§AR-store.4). The
//! daemon implements `akoe_net::ReadCache` over it. Its log lines carry no
//! content (§AR-overview.6).
