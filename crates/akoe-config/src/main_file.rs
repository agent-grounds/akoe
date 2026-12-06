//! `~/.config/akoe/akoe.toml`: what spans accounts (§FS-privacy.2.1).
//!
//! It lists the accounts, in the order `akoe config sources` prints their
//! blocks (§AR-forge.5); the owner's identities across all accounts, by
//! network (§FS-names.4.2); the one account that reports a room seen from two
//! (§FS-names.5); and the path every block's `command` names
//! (§FS-interfaces.1.1).
//!
//! ```toml
//! forge = "/usr/bin/akoe-forge"
//! accounts = ["mail-me", "wa-me"]
//!
//! [identities]
//! mail = ["owner@example.org"]
//! whatsapp = ["+15550100"]
//!
//! [report_from]
//! "whatsapp:G@g.us" = "wa-me"
//! ```

use std::collections::BTreeMap;

use akoe_model::{AccountName, Network, PersonId, Room};

use crate::layout::RESERVED_ACCOUNT;
use crate::mail::address;
use crate::tree::{Doc, Item, Table};

/// The executable every source block names when the file names none: the path
/// the specs' examples use (§FS-interfaces.1.1).
pub const DEFAULT_FORGE: &str = "/usr/bin/akoe-forge";

/// What `akoe.toml` declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Main {
    pub(crate) forge: String,
    pub(crate) accounts: Vec<AccountName>,
    pub(crate) identities: BTreeMap<Network, Vec<PersonId>>,
    pub(crate) report_from: Vec<(Room, AccountName)>,
}

impl Default for Main {
    fn default() -> Self {
        Self {
            forge: DEFAULT_FORGE.to_owned(),
            accounts: Vec::new(),
            identities: BTreeMap::new(),
            report_from: Vec::new(),
        }
    }
}

/// Reads `akoe.toml`'s root table.
pub(crate) fn parse(doc: &mut Doc<'_>, mut root: Table<'_, '_>) -> Main {
    let mut main = Main::default();
    if let Some(f) = root.take("forge") {
        match f.str(doc) {
            Some(s) if s.starts_with('/') && !s.chars().any(char::is_control) => {
                s.clone_into(&mut main.forge);
            }
            Some(_) => f.fail(
                doc,
                "the forge is an absolute path, since ephor runs it without a shell",
            ),
            None => {}
        }
    }
    if let Some(a) = root.take("accounts") {
        main.accounts = accounts(doc, &a);
    }
    if let Some(t) = root.take("identities").and_then(|i| i.table(doc)) {
        main.identities = identities(doc, t);
    }
    if let Some(mut t) = root.take("report_from").and_then(|i| i.table(doc)) {
        for e in t.entries("room") {
            let room = e.key.parse::<Room>();
            let account = e.item.parse::<AccountName>(doc);
            match (room, account) {
                (Ok(r), Some(a)) => main.report_from.push((r, a)),
                (Err(err), _) => doc.fail(
                    Some(e.key_span),
                    &e.item.path,
                    format!("not a valid room: {}", err.why),
                ),
                _ => {}
            }
        }
        t.finish(doc);
    }
    root.finish(doc);
    main
}

fn accounts(doc: &mut Doc<'_>, item: &Item<'_, '_>) -> Vec<AccountName> {
    let mut out: Vec<AccountName> = Vec::new();
    for i in item.array(doc).unwrap_or_default() {
        let Some(name) = i.parse::<AccountName>(doc) else {
            continue;
        };
        if name.as_str() == RESERVED_ACCOUNT {
            i.fail(
                doc,
                "`akoe` is the main file's name and cannot be an account's",
            );
        } else if out.contains(&name) {
            i.fail(doc, "listed twice");
        } else {
            out.push(name);
        }
    }
    out
}

fn identities(doc: &mut Doc<'_>, mut t: Table<'_, '_>) -> BTreeMap<Network, Vec<PersonId>> {
    let mut out = BTreeMap::new();
    for n in Network::ALL {
        let Some(item) = t.take(n.as_str()) else {
            continue;
        };
        let ids = if n == Network::Mail {
            item.strings(doc)
                .unwrap_or_default()
                .iter()
                .filter_map(|(i, s)| address(doc, i, s).and_then(|a| a.parse().ok()))
                .collect()
        } else {
            item.parse_all::<PersonId>(doc).unwrap_or_default()
        };
        out.insert(n, ids);
    }
    t.finish(doc);
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn main_of(text: &str) -> (Main, Vec<String>) {
        let mut doc = Doc::new(Path::new("akoe.toml"), text);
        let root = doc.parse().unwrap();
        let m = parse(&mut doc, Table::root(&root));
        (m, doc.problems.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn the_owners_identities_span_accounts() {
        // §FS-names.4.2's example: the owner is in group G from +1 555 0100 and +1 555 0101.
        let (m, p) = main_of(
            "accounts = [\"wa-a\", \"wa-b\"]\n[identities]\nwhatsapp = [\"+15550100\", \
             \"+15550101\"]\nmail = [\"Owner@Example.org\"]\n[report_from]\n\"whatsapp:G@g.us\" \
             = \"wa-a\"\n",
        );
        assert!(p.is_empty(), "{p:?}");
        assert_eq!(m.forge, DEFAULT_FORGE);
        assert_eq!(m.accounts.len(), 2);
        assert_eq!(m.identities[&Network::WhatsApp].len(), 2);
        assert_eq!(
            m.identities[&Network::Mail][0].as_str(),
            "owner@example.org"
        );
        assert_eq!(m.report_from[0].0.to_string(), "whatsapp:G@g.us");
        assert_eq!(m.report_from[0].1.as_str(), "wa-a");
    }

    #[test]
    fn a_bad_entry_is_named_and_not_quoted() {
        let (_, p) = main_of(
            "forge = \"akoe forge\"\naccounts = [\"mail-me\", \"mail-me\", \"akoe\", \"wa:me\"]\n\
             [identities]\nmail = [\"not-an-address\"]\nfax = []\n[report_from]\n\"G@g.us\" = \
             \"wa-a\"\n",
        );
        assert_eq!(p.len(), 7, "{p:?}");
        assert!(p[0].starts_with("akoe.toml:1:9: forge: the forge is an absolute path"));
        assert!(p[1].ends_with("accounts[1]: listed twice"));
        assert!(p[2].contains("accounts[2]: `akoe` is the main file's name"));
        assert!(p[3].contains("accounts[3]: not a valid account name"));
        assert!(p[4].contains("identities.mail[0]: not a mail address"));
        assert!(p[5].ends_with("identities.fax: unknown key"));
        assert!(p[6].contains("report_from.<room>: not a valid room"));
        assert!(p.iter().all(|l| !l.contains("G@g.us")));
    }
}
