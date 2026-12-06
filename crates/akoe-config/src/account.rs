//! One account's file, `~/.config/akoe/<account>.toml` (§FS-privacy.2.1): its
//! network, whose account it is, who may send through it, whether it answers
//! ephor, its quota, and its scopes (§FS-interfaces.2.2, §FS-sending.8,
//! §FS-record.4.3, §FS-record.7).
//!
//! ```toml
//! network = "mail"
//! ownership = "own"            # or "organization"
//! replies = true
//! senders = ["crop-warden"]
//! quota = "2 GiB"
//! quota_warning = "90%"
//!
//! [mail]
//! address = "owner@example.org"
//! imap = { host = "imap.example.org" }
//! smtp = { host = "smtp.example.org" }
//!
//! [[scope]]
//! provider = "mail-me"
//! folders = ["INBOX"]
//! sent = "Sent"
//! archive = "Archive"
//! selection = "all-delivered"
//! ```
//!
//! An account with no scope is declared but not activated: nothing is read
//! from it, and it prints no block, until `akoe pair` writes the scope the
//! person confirmed (§FS-record.7).

use akoe_model::scope::RoomMode;
use akoe_model::{AccountName, Network, PersonId, ProjectName};

use crate::mail::{self, MailSettings};
use crate::quota::{self, Quota};
use crate::scopes::{self, Source};
use crate::tree::{Doc, Item, Table};
use crate::{chat, scopes::catch_all_direct};

/// Whose account it is (§FS-interfaces.2.2, §FS-privacy.5.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Ownership {
    /// The owner's own: every source of it is proposed private, and as `me`'s
    /// fallback.
    #[default]
    Own,
    /// An organization's: its scopes of rooms alone are not private.
    Organization,
}

impl Ownership {
    /// The word the configuration writes.
    pub fn as_str(self) -> &'static str {
        match self {
            Ownership::Own => "own",
            Ownership::Organization => "organization",
        }
    }
}

/// One account, as its file declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Its name, the file's.
    pub name: AccountName,
    /// Its network.
    pub network: Network,
    /// Whose it is.
    pub ownership: Ownership,
    /// The remote identity `akoe pair` verified, if it has run
    /// (§FS-names.4.1); one of the owner's identities (§FS-names.4.2).
    pub identity: Option<PersonId>,
    /// Whether it answers ephor's replies; off, its threads carry no reply
    /// descriptor and a reply is refused (§FS-sending.8).
    pub replies: bool,
    /// The projects `akoe send --as` may name on it (§FS-sending.8).
    pub senders: Vec<ProjectName>,
    /// Its record quota (§FS-record.4.3).
    pub quota: Option<Quota>,
    /// How long before a session or grant's stated end `akoe:attention` lists
    /// it, in days (§FS-privacy.1).
    pub expiry_warning_days: Option<u32>,
    /// A keeper's maximum lease age, in seconds, where it sets one
    /// (§FS-record.3.7).
    pub max_lease_age_seconds: Option<u32>,
    /// The `timeout_seconds` its blocks carry, where it overrides the
    /// network's (§FS-interfaces.2.3).
    pub timeout_seconds: Option<u32>,
    /// The quiet after the owner's last word that closes an episode, in hours,
    /// where a chat account sets one (§FS-names.1.5.1).
    pub quiet_hours: Option<u32>,
    /// How a mail account is reached; `None` on every other network.
    pub mail: Option<MailSettings>,
    /// Each room's chosen attention mode, sorted by spelling; a room not
    /// listed is read as `all` (§FS-record.7.1).
    pub attention: Vec<RoomMode>,
    /// Its sources, in the order the file lists them.
    pub sources: Vec<Source>,
}

/// Reads an account's root table.
pub(crate) fn parse(
    doc: &mut Doc<'_>,
    mut root: Table<'_, '_>,
    name: AccountName,
) -> Option<Account> {
    let before = doc.problems.len();
    let network = root.require(doc, "network").and_then(|i| network(doc, &i));
    let ownership = match root.take("ownership") {
        None => Some(Ownership::Own),
        Some(i) => match i.str(doc) {
            Some("own") => Some(Ownership::Own),
            Some("organization") => Some(Ownership::Organization),
            Some(_) => {
                i.fail(doc, "expected own or organization");
                None
            }
            None => None,
        },
    };
    let identity = root.take("identity");
    let replies = root.take("replies").map_or(Some(true), |i| i.bool(doc));
    let senders = root.take("senders").map(|i| senders(doc, &i));
    let quota = root.take("quota").and_then(|i| quota::size(doc, &i));
    let warning = root.take("quota_warning");
    let expiry = root.take("expiry_warning_days").and_then(|i| i.u32(doc, 1));
    let lease = root.take("max_lease_age_seconds");
    let timeout = root.take("timeout_seconds").and_then(|i| i.u32(doc, 1));
    let quiet = root.take("quiet_hours");
    let mail_table = root.take("mail");
    let attention = root.take("attention");
    let Some(network) = network else {
        root.finish(doc);
        return None;
    };
    let identity = identity.and_then(|i| {
        let s = i.str(doc)?;
        if network == Network::Mail {
            mail::address(doc, &i, s).and_then(|a| a.parse().ok())
        } else {
            i.parse::<PersonId>(doc)
        }
    });
    let warning = match (warning, quota) {
        (None, _) => None,
        (Some(w), Some(q)) => quota::warning(doc, &w, q),
        (Some(w), None) => {
            w.fail(doc, "a warning level is declared beside a quota");
            None
        }
    };
    let lease = lease.and_then(|i| {
        if network.shape() != akoe_model::network::Shape::Keeper {
            i.fail(doc, "only a keeper holds a lease");
            return None;
        }
        i.u32(doc, 1)
    });
    let quiet = quiet.and_then(|i| {
        if network == Network::Mail {
            i.fail(doc, "a mail account cuts no stream into episodes");
            return None;
        }
        i.u32(doc, 1)
    });
    let mail = match (network, mail_table) {
        (Network::Mail, Some(i)) => i.table(doc).and_then(|t| mail::settings(doc, t)),
        (Network::Mail, None) => {
            doc.fail(None, &root.path.key("mail"), "missing");
            None
        }
        (_, Some(i)) => {
            i.fail(doc, "only a mail account has a [mail] table");
            None
        }
        (_, None) => None,
    };
    let attention = match (network, attention) {
        (_, None) => Vec::new(),
        (Network::Mail, Some(i)) => {
            i.fail(doc, "a mail account chooses no attention per room");
            Vec::new()
        }
        (_, Some(i)) => i
            .table(doc)
            .map(|t| chat::attention(doc, t, network))
            .unwrap_or_default(),
    };
    let sources = scopes::parse_all(
        doc,
        &mut root,
        network,
        ownership.unwrap_or_default(),
        &attention,
    );
    root.finish(doc);
    if doc.problems.len() > before {
        return None;
    }
    Some(Account {
        name,
        network,
        ownership: ownership?,
        identity,
        replies: replies?,
        senders: senders.unwrap_or_default(),
        quota: quota.map(|bytes| Quota { bytes, warning }),
        expiry_warning_days: expiry,
        max_lease_age_seconds: lease,
        timeout_seconds: timeout,
        quiet_hours: quiet,
        mail,
        attention,
        sources: sources?,
    })
}

fn network(doc: &mut Doc<'_>, item: &Item<'_, '_>) -> Option<Network> {
    match item.str(doc)? {
        "mail" => Some(Network::Mail),
        "whatsapp" => Some(Network::WhatsApp),
        "signal" => Some(Network::Signal),
        "slack" => Some(Network::Slack),
        "discord" => Some(Network::Discord),
        "matrix" => Some(Network::Matrix),
        _ => {
            item.fail(
                doc,
                "expected mail, whatsapp, signal, slack, discord or matrix",
            );
            None
        }
    }
}

fn senders(doc: &mut Doc<'_>, item: &Item<'_, '_>) -> Vec<ProjectName> {
    let mut out: Vec<ProjectName> = Vec::new();
    for i in item.array(doc).unwrap_or_default() {
        match i.parse::<ProjectName>(doc) {
            Some(p) if out.contains(&p) => i.fail(doc, "listed twice"),
            Some(p) => out.push(p),
            None => {}
        }
    }
    out
}

impl Account {
    /// The source of the scope named `scope`, as a block's `account` and
    /// `scope` keys name it (§FS-interfaces.1.2).
    pub fn source(&self, scope: &akoe_model::ScopeName) -> Option<&Source> {
        self.sources.iter().find(|s| &s.scope.name == scope)
    }

    /// Every declared scope, as `akoe config show` reports them (§FS-record.7).
    pub fn scopes(&self) -> Vec<akoe_model::Scope> {
        self.sources.iter().map(|s| s.scope.clone()).collect()
    }

    /// The source holding the direct conversations no other scope names: on
    /// an organization's account, its direct scope (§FS-interfaces.2.2).
    pub fn direct_source(&self) -> Option<&Source> {
        self.sources.iter().find(|s| catch_all_direct(&s.scope))
    }

    /// The source that holds `venue`, if any scope does (§FS-names.6).
    pub fn source_holding(&self, venue: scopes::VenueRef<'_>) -> Option<&Source> {
        scopes::holding(&self.sources, venue)
    }
}
