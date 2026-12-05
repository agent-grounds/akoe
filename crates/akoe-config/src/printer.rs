//! What `akoe config sources` proposes for ephor's configuration, for the
//! person to paste from and never written by Akoe (§FS-interfaces.2.3,
//! §AR-forge.5).
//!
//! The blocks, the private sources, the fallback claims and `me`'s status
//! provider depend on the configuration alone, so printing again after an
//! unrelated change gives the same bytes for every block that did not change:
//! ephor refuses to recover a saved send through a changed block. The rooms
//! seen come from the stores, which `akoed` reads; [`rooms_seen`] only sorts
//! them (§AR-crates.1).

use std::collections::BTreeMap;

use akoe_model::{AccountName, ProjectName, ProviderName, Room, ScopeName};
use serde::Serialize;

use crate::account::{Account, Ownership};
use crate::config::Config;
use crate::scopes::{Source, catch_all_direct, holds_direct};

/// The ephor project whose row is the owner's own (§FS-names.3.2).
pub const ME: &str = "me";

/// The command of Akoe's own status row, run by ephor's `custom-status`
/// provider under `me` (§FS-interfaces.8, §AR-forge.7).
pub const ATTENTION_COMMAND: &str = "akoe attention";

/// One status.json block: `account` and `scope` explicit in every block, so
/// splitting the account later leaves it byte-identical (§FS-interfaces.1.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceBlock {
    /// ephor's name for the source's rows, permanent.
    pub provider: ProviderName,
    /// The path of `akoe-forge`.
    pub command: String,
    /// The Akoe account.
    pub account: AccountName,
    /// The account's scope.
    pub scope: ScopeName,
    /// A timeout fit for the network (§FS-interfaces.2.3).
    pub timeout_seconds: u32,
}

/// A status provider block for a project of ephor's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatusProvider {
    /// Always `custom-status`.
    pub provider: String,
    /// `akoe attention`.
    pub command: String,
    /// Always `answer`, ephor's answer envelope.
    pub format: String,
}

/// Where a source's direct conversations land when they name no project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Home {
    /// The owner's `me` row.
    Me,
    /// The project that owns the scope (§FS-interfaces.2.2).
    Project(ProjectName),
}

/// Everything the printer proposes but the rooms seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// One block per source, in the configuration's order.
    pub sources: Vec<SourceBlock>,
    /// A proposed `work.private.sources`, in the same order.
    pub private_sources: Vec<ProviderName>,
    /// Proposed fallback claims by ephor project, `me` always among them.
    pub fallback_sources: BTreeMap<String, Vec<ProviderName>>,
    /// `me`'s status provider, kept apart from the site `sources`.
    pub providers: BTreeMap<String, Vec<StatusProvider>>,
}

/// Whether ephor should list the source as private: every source of the
/// owner's own account, and every source of an organization's account whose
/// scope holds a direct conversation, its direct scope and any project scope
/// that names a direct chat (§FS-privacy.5.1, §FS-interfaces.2.2).
pub fn is_private(account: &Account, source: &Source) -> bool {
    account.ownership == Ownership::Own || holds_direct(&source.scope)
}

/// The fallback home proposed for the source: `me` for every source of the
/// owner's own account and for an organization account's direct scope, the
/// owning project for a project's scope, and none for an organization's rooms
/// (§FS-interfaces.2.3, §FS-interfaces.2.2, §FS-privacy.5.4).
pub fn fallback_home(account: &Account, source: &Source) -> Option<Home> {
    if account.ownership == Ownership::Own || catch_all_direct(&source.scope) {
        return Some(Home::Me);
    }
    source.project.clone().map(Home::Project)
}

impl Config {
    /// The printer's proposal (§FS-interfaces.2.3).
    pub fn proposal(&self) -> Proposal {
        let mut p = Proposal {
            sources: Vec::new(),
            private_sources: Vec::new(),
            fallback_sources: BTreeMap::from([(ME.to_owned(), Vec::new())]),
            providers: BTreeMap::from([(
                ME.to_owned(),
                vec![StatusProvider {
                    provider: "custom-status".to_owned(),
                    command: ATTENTION_COMMAND.to_owned(),
                    format: "answer".to_owned(),
                }],
            )]),
        };
        for a in &self.accounts {
            for s in &a.sources {
                p.sources.push(SourceBlock {
                    provider: s.provider.clone(),
                    command: self.forge.clone(),
                    account: a.name.clone(),
                    scope: s.scope.name.clone(),
                    timeout_seconds: a.block_timeout_seconds(),
                });
                if is_private(a, s) {
                    p.private_sources.push(s.provider.clone());
                }
                let home = match fallback_home(a, s) {
                    None => continue,
                    Some(Home::Me) => ME.to_owned(),
                    Some(Home::Project(project)) => project.to_string(),
                };
                p.fallback_sources
                    .entry(home)
                    .or_default()
                    .push(s.provider.clone());
            }
        }
        p
    }
}

impl Proposal {
    /// The blocks as JSON, as `config-sources` answers them.
    pub fn sources_json(&self) -> Vec<serde_json::Value> {
        self.sources.iter().map(to_value).collect()
    }

    /// The private list as JSON strings.
    pub fn private_json(&self) -> Vec<String> {
        self.private_sources
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// The fallback claims as JSON, `{"me": [...], ...}`.
    pub fn fallback_json(&self) -> serde_json::Value {
        to_value(&self.fallback_sources)
    }

    /// `me`'s providers as JSON.
    pub fn providers_json(&self) -> serde_json::Value {
        to_value(&self.providers)
    }
}

fn to_value<T: Serialize>(t: &T) -> serde_json::Value {
    // Plain data with string keys: serializing it cannot fail.
    serde_json::to_value(t).unwrap_or(serde_json::Value::Null)
}

/// Every distinct room seen, sorted by its spelling, with the accounts that
/// saw it, sorted and once each (§AR-forge.5, §FS-names.3.1).
pub fn rooms_seen(
    seen: impl IntoIterator<Item = (Room, AccountName)>,
) -> Vec<(Room, Vec<AccountName>)> {
    let mut by: BTreeMap<String, (Room, Vec<AccountName>)> = BTreeMap::new();
    for (room, account) in seen {
        let entry = by
            .entry(room.to_string())
            .or_insert_with(|| (room, Vec::new()));
        if !entry.1.contains(&account) {
            entry.1.push(account);
        }
    }
    by.into_values()
        .map(|(r, mut accounts)| {
            accounts.sort();
            (r, accounts)
        })
        .collect()
}
