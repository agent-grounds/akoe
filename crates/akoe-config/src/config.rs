//! The whole configuration: `akoe.toml` and every account's file, loaded and
//! checked together, so nothing applies until every file is right
//! (§FS-privacy.2.1, §FS-record.7).
//!
//! Every account `akoe.toml` lists has a file and every file is listed, so an
//! account cannot be dropped or added by a stray file. A provider name is one
//! source's across all accounts, since ephor keys rows by it
//! (§FS-interfaces.1.2). Each scope's owner identities are the owner's on its
//! network across every account (§FS-names.4.2).

use std::path::{Path, PathBuf};

use akoe_model::{AccountName, Network, PersonId, ProviderName, Room};

use crate::account::{self, Account};
use crate::error::{ConfigError, KeyPath, Problem};
use crate::layout::{Layout, MAIN_FILE};
use crate::main_file::{self, Main};
use crate::scopes::Source;
use crate::tree::{Doc, Table};

/// Akoe's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The executable every source block names (§FS-interfaces.1.1).
    pub forge: String,
    /// The owner's identities `akoe.toml` lists, by network (§FS-names.4.2).
    pub identities: std::collections::BTreeMap<Network, Vec<PersonId>>,
    /// The account that alone reports each room named, of the accounts that
    /// see it (§FS-names.5).
    pub report_from: Vec<(Room, AccountName)>,
    /// The accounts, in `akoe.toml`'s order.
    pub accounts: Vec<Account>,
}

impl Config {
    /// The configuration under `layout`'s `~/.config/akoe`. A directory that
    /// does not exist, or holds no file, is a configuration with no account.
    pub fn load(layout: &Layout) -> Result<Self, ConfigError> {
        let dir = layout.config_dir();
        let mut problems = Vec::new();
        let mut main = None;
        let mut files = Vec::new();
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::empty()),
            Err(e) => {
                return Err(ConfigError {
                    problems: vec![Problem::file(&dir, format!("cannot read: {e}"))],
                });
            }
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|x| x == "toml")
                    && p.file_name()
                        .is_some_and(|n| !n.to_string_lossy().starts_with('.'))
                    && p.is_file()
            })
            .collect();
        paths.sort();
        for p in paths {
            match std::fs::read_to_string(&p) {
                Ok(text) if p.file_name().is_some_and(|n| n == MAIN_FILE) => main = Some(text),
                Ok(text) => files.push((p, text)),
                Err(e) => problems.push(Problem::file(&p, format!("cannot read: {e}"))),
            }
        }
        assemble(&dir, main.as_deref(), &files, problems)
    }

    /// The configuration from texts, as if `dir` held `akoe.toml` with `main`
    /// and `<name>.toml` with each account's text: what tests load.
    pub fn from_texts(
        dir: &Path,
        main: Option<&str>,
        accounts: &[(&str, &str)],
    ) -> Result<Self, ConfigError> {
        let files: Vec<(PathBuf, String)> = accounts
            .iter()
            .map(|(n, t)| (dir.join(format!("{n}.toml")), (*t).to_owned()))
            .collect();
        assemble(dir, main, &files, Vec::new())
    }

    /// A configuration with no account.
    pub fn empty() -> Self {
        let m = Main::default();
        Self {
            forge: m.forge,
            identities: m.identities,
            report_from: m.report_from,
            accounts: Vec::new(),
        }
    }

    /// The account named `name`.
    pub fn account(&self, name: &AccountName) -> Option<&Account> {
        self.accounts.iter().find(|a| &a.name == name)
    }

    /// The account and source a provider name is, as a row key's provider is
    /// resolved in `akoed` (§AR-rpc.2.2, §FS-interfaces.7).
    pub fn source_by_provider(&self, provider: &ProviderName) -> Option<(&Account, &Source)> {
        self.accounts.iter().find_map(|a| {
            a.sources
                .iter()
                .find(|s| &s.provider == provider)
                .map(|s| (a, s))
        })
    }

    /// The owner's identities on `network`, across every account: those
    /// `akoe.toml` lists, each account's verified identity, and each mail
    /// account's address (§FS-names.4.2).
    pub fn owner_identities(&self, network: Network) -> Vec<PersonId> {
        owner_identities(&self.identities, &self.accounts, network)
    }

    /// Whether `account` reports `room`: every account that sees a room does,
    /// unless `report_from` names another (§FS-names.5).
    pub fn reports_room(&self, account: &AccountName, room: &Room) -> bool {
        self.report_from
            .iter()
            .find(|(r, _)| r == room)
            .is_none_or(|(_, a)| a == account)
    }
}

fn owner_identities(
    listed: &std::collections::BTreeMap<Network, Vec<PersonId>>,
    accounts: &[Account],
    network: Network,
) -> Vec<PersonId> {
    let mut out: Vec<PersonId> = listed.get(&network).cloned().unwrap_or_default();
    for a in accounts.iter().filter(|a| a.network == network) {
        let address = a.mail.as_ref().and_then(|m| m.address.parse().ok());
        for id in a.identity.iter().cloned().chain(address) {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

fn assemble(
    dir: &Path,
    main_text: Option<&str>,
    files: &[(PathBuf, String)],
    mut problems: Vec<Problem>,
) -> Result<Config, ConfigError> {
    let main_path = dir.join(MAIN_FILE);
    let main = match main_text {
        None => Main::default(),
        Some(text) => {
            let mut doc = Doc::new(&main_path, text);
            let m = doc
                .parse()
                .map(|root| main_file::parse(&mut doc, Table::root(&root)));
            problems.extend(doc.into_problems());
            m.unwrap_or_default()
        }
    };
    let mut accounts = Vec::new();
    for (path, _) in files {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        let listed = stem
            .as_deref()
            .and_then(|s| s.parse::<AccountName>().ok())
            .is_some_and(|n| main.accounts.contains(&n));
        if !listed {
            problems.push(Problem::file(
                path,
                "not an account listed in akoe.toml's accounts; list it there, or move the file \
                 away",
            ));
        }
    }
    for name in &main.accounts {
        let wanted = dir.join(format!("{name}.toml"));
        let Some((path, text)) = files.iter().find(|(p, _)| *p == wanted) else {
            problems.push(Problem {
                file: main_path.clone(),
                at: None,
                key: Some(KeyPath::root().key("accounts")),
                why: format!("lists {name}, which has no file {name}.toml"),
            });
            continue;
        };
        let mut doc = Doc::new(path, text);
        if let Some(root) = doc.parse()
            && let Some(a) = account::parse(&mut doc, Table::root(&root), name.clone())
        {
            accounts.push((path.clone(), a));
        }
        problems.extend(doc.into_problems());
    }
    cross_check(&main_path, &main, &accounts, &mut problems);
    if !problems.is_empty() {
        return Err(ConfigError { problems });
    }
    let mut accounts: Vec<Account> = accounts.into_iter().map(|(_, a)| a).collect();
    let owners: Vec<Vec<PersonId>> = accounts
        .iter()
        .map(|a| owner_identities(&main.identities, &accounts, a.network))
        .collect();
    for (a, owner) in accounts.iter_mut().zip(owners) {
        for s in &mut a.sources {
            s.scope.owner.clone_from(&owner);
        }
    }
    Ok(Config {
        forge: main.forge,
        identities: main.identities,
        report_from: main.report_from,
        accounts,
    })
}

fn cross_check(
    main_path: &Path,
    main: &Main,
    accounts: &[(PathBuf, Account)],
    problems: &mut Vec<Problem>,
) {
    for (i, (path, a)) in accounts.iter().enumerate() {
        for (j, s) in a.sources.iter().enumerate() {
            let other = accounts[..i]
                .iter()
                .find(|(_, b)| b.sources.iter().any(|t| t.provider == s.provider));
            if let Some((_, b)) = other {
                problems.push(Problem {
                    file: path.clone(),
                    at: None,
                    key: Some(KeyPath::root().key("scope").index(j).key("provider")),
                    why: format!(
                        "the provider name is already a source of {}: ephor keys rows by it",
                        b.name
                    ),
                });
            }
        }
    }
    for (room, name) in &main.report_from {
        let why = match accounts.iter().find(|(_, a)| &a.name == name) {
            None => format!("{name} is not an account akoe.toml lists"),
            Some((_, a)) if room.scheme() != a.network.as_str() => {
                format!("{name} is not on this room's network")
            }
            Some(_) => continue,
        };
        problems.push(Problem {
            file: main_path.to_owned(),
            at: None,
            key: Some(KeyPath::root().key("report_from").masked("room")),
            why,
        });
    }
}
