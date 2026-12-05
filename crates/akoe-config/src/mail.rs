//! A mail account's settings and the mail choices of its scopes
//! (§FS-record.7, §FS-record.7.2, §AR-networks.4).
//!
//! The `[mail]` table says how the account is reached: its address, the IMAP
//! and SMTP servers, always over TLS with the certificate verified, and how it
//! authenticates; never the secret itself (§FS-privacy.1). A scope names the
//! folders it reads, Sent, the archive folder settle moves threads into, the
//! scope offered first or all delivered mail, the senders excluded by address
//! (§FS-record.7.1), and for an account split by label the label rooms it
//! holds or the threads in none (§FS-names.3.3).

use std::path::PathBuf;

use akoe_model::scope::{LabelSelection, MailScope, MailSelection};

use crate::tree::{Doc, Item, Table};

/// How a mail connection starts TLS; there is no plaintext (§AR-networks.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tls {
    /// TLS from the first byte, as on ports 993 and 465.
    Implicit,
    /// `STARTTLS` before any credential, as on ports 143 and 587.
    StartTls,
}

impl Tls {
    /// The word the configuration writes.
    pub fn as_str(self) -> &'static str {
        match self {
            Tls::Implicit => "implicit",
            Tls::StartTls => "starttls",
        }
    }
}

/// One mail server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailServer {
    /// Its host name.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// How TLS starts.
    pub tls: Tls,
}

/// How the account authenticates; the secret is under `~/.secrets/akoe/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailAuth {
    /// A password issued for Akoe alone, typed at `akoe pair` (§FS-privacy.1).
    AppPassword,
    /// A provider-approved OAuth grant.
    OAuth,
}

impl MailAuth {
    /// The word the configuration writes.
    pub fn as_str(self) -> &'static str {
        match self {
            MailAuth::AppPassword => "app-password",
            MailAuth::OAuth => "oauth",
        }
    }
}

/// A mail account's `[mail]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailSettings {
    /// The account's address, lower case: what it sends from, and the address
    /// its label rooms are spelled with (§FS-names.3.3).
    pub address: String,
    /// The login, the address unless it says otherwise.
    pub login: String,
    /// How it authenticates.
    pub auth: MailAuth,
    /// A Gmail account, which refuses settle until a Gmail test account has
    /// proven the move (§AR-networks.4).
    pub gmail: bool,
    /// The IMAP server.
    pub imap: MailServer,
    /// The SMTP server; an account with none cannot send.
    pub smtp: Option<MailServer>,
    /// Trust roots read beside the system's, for a private server or a test
    /// server; the certificate is still verified (§FS-privacy.1).
    pub ca_file: Option<PathBuf>,
}

/// A mail address, lower case as an author is reported (§FS-names.4.4).
pub(crate) fn address(doc: &mut Doc<'_>, item: &Item<'_, '_>, s: &str) -> Option<String> {
    let ok = s.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty() && !domain.is_empty() && !domain.contains('@')
    }) && !s.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok {
        Some(s.to_lowercase())
    } else {
        item.fail(doc, "not a mail address");
        None
    }
}

/// Reads the `[mail]` table.
pub(crate) fn settings(doc: &mut Doc<'_>, mut t: Table<'_, '_>) -> Option<MailSettings> {
    let addr = t
        .require(doc, "address")
        .and_then(|i| i.str(doc).and_then(|s| address(doc, &i, s)));
    let login = t.take("login").and_then(|i| plain(doc, &i));
    let auth = match t.take("auth") {
        None => Some(MailAuth::AppPassword),
        Some(i) => match i.str(doc) {
            Some("app-password") => Some(MailAuth::AppPassword),
            Some("oauth") => Some(MailAuth::OAuth),
            Some(_) => {
                i.fail(doc, "expected app-password or oauth");
                None
            }
            None => None,
        },
    };
    let gmail = t.take("gmail").map_or(Some(false), |i| i.bool(doc));
    let imap = t
        .require(doc, "imap")
        .and_then(|i| i.table(doc))
        .and_then(|s| server(doc, s, 993));
    let smtp = t
        .take("smtp")
        .map(|i| i.table(doc).and_then(|s| server(doc, s, 465)));
    let ca_file = t.take("ca_file").map(|i| match i.str(doc) {
        Some(p) if p.starts_with('/') => Some(PathBuf::from(p)),
        Some(_) => {
            i.fail(doc, "expected an absolute path");
            None
        }
        None => None,
    });
    let span = t.path.clone();
    t.finish(doc);
    let (address, auth, gmail, imap) = (addr?, auth?, gmail?, imap?);
    if !gmail && is_gmail_host(&imap.host) {
        doc.fail(None, &span.key("gmail"), "a Gmail host needs gmail = true");
        return None;
    }
    Some(MailSettings {
        login: login.unwrap_or_else(|| address.clone()),
        address,
        auth,
        gmail,
        imap,
        smtp: match smtp {
            None => None,
            Some(s) => Some(s?),
        },
        ca_file: match ca_file {
            None => None,
            Some(c) => Some(c?),
        },
    })
}

fn is_gmail_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "imap.gmail.com" || h.ends_with(".gmail.com") || h.ends_with(".googlemail.com")
}

fn plain(doc: &mut Doc<'_>, item: &Item<'_, '_>) -> Option<String> {
    let s = item.str(doc)?;
    if s.is_empty() || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        item.fail(doc, "expected a word with no spaces");
        return None;
    }
    Some(s.to_owned())
}

fn server(doc: &mut Doc<'_>, mut t: Table<'_, '_>, implicit_port: u16) -> Option<MailServer> {
    let host = t.require(doc, "host").and_then(|i| plain(doc, &i));
    let port = match t.take("port") {
        None => Some(implicit_port),
        Some(i) => i.uint(doc, 1).and_then(|p| {
            u16::try_from(p)
                .inspect_err(|_| i.fail(doc, "a port is at most 65535"))
                .ok()
        }),
    };
    let tls = match t.take("tls") {
        None => port.map(|p| {
            if p == implicit_port {
                Tls::Implicit
            } else {
                Tls::StartTls
            }
        }),
        Some(i) => match i.str(doc) {
            Some("implicit") => Some(Tls::Implicit),
            Some("starttls") => Some(Tls::StartTls),
            Some(_) => {
                i.fail(doc, "expected implicit or starttls: there is no plaintext");
                None
            }
            None => None,
        },
    };
    t.finish(doc);
    Some(MailServer {
        host: host?,
        port: port?,
        tls: tls?,
    })
}

/// Reads a scope's mail choices.
pub(crate) fn scope(doc: &mut Doc<'_>, t: &mut Table<'_, '_>) -> Option<MailScope> {
    let folders = t.require(doc, "folders").and_then(|i| folders(doc, &i));
    let sent = t.take("sent").map(|i| plain_folder(doc, &i));
    let archive = t.take("archive").map(|i| plain_folder(doc, &i));
    let selection = t.require(doc, "selection").and_then(|i| match i.str(doc) {
        Some("filtered") => Some(MailSelection::Filtered),
        Some("all-delivered") => Some(MailSelection::AllDelivered),
        Some(_) => {
            i.fail(doc, "expected filtered or all-delivered");
            None
        }
        None => None,
    });
    let excluded = t.take("excluded_senders").map(|i| {
        i.strings(doc)
            .unwrap_or_default()
            .iter()
            .filter_map(|(i, s)| address(doc, i, s))
            .collect::<Vec<_>>()
    });
    let labels = t.take("labels").map(|i| labels(doc, &i));
    let (folders, selection) = (folders?, selection?);
    let sent = sent.unwrap_or(Some(None))?;
    let archive = archive.unwrap_or(Some(None))?;
    let named_twice = sent
        .iter()
        .chain(archive.iter())
        .any(|f| folders.contains(f))
        || (sent.is_some() && sent == archive);
    if named_twice {
        doc.fail(
            None,
            &t.path,
            "Sent and the archive folder are each read once: list neither among folders, nor \
             one as the other",
        );
        return None;
    }
    Some(MailScope {
        folders,
        sent,
        archive,
        selection,
        excluded_senders: excluded.unwrap_or_default(),
        labels: labels.unwrap_or(Some(LabelSelection::Any))?,
    })
}

fn plain_folder(doc: &mut Doc<'_>, item: &Item<'_, '_>) -> Option<Option<String>> {
    let s = item.str(doc)?;
    if s.is_empty() || s.chars().any(char::is_control) {
        item.fail(doc, "not a folder name");
        return None;
    }
    Some(Some(s.to_owned()))
}

fn folders(doc: &mut Doc<'_>, item: &Item<'_, '_>) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for (i, s) in item.strings(doc)? {
        if s.is_empty() || s.chars().any(char::is_control) {
            i.fail(doc, "not a folder name");
        } else if out.iter().any(|f| f == s) {
            i.fail(doc, "listed twice");
        } else {
            out.push(s.to_owned());
        }
    }
    if out.is_empty() {
        item.fail(doc, "a mail scope reads at least one folder");
        return None;
    }
    Some(out)
}

fn labels(doc: &mut Doc<'_>, item: &Item<'_, '_>) -> Option<LabelSelection> {
    if item.is_str() {
        return match item.str(doc) {
            Some("none") => Some(LabelSelection::NoRoom),
            _ => {
                item.fail(
                    doc,
                    "expected a list of labels, or \"none\" for the threads in no label room",
                );
                None
            }
        };
    }
    let mut out: Vec<String> = Vec::new();
    for (i, s) in item.strings(doc)? {
        if s.is_empty() || s.chars().any(char::is_control) {
            i.fail(doc, "not a label");
        } else if out.iter().any(|l| l == s) {
            i.fail(doc, "listed twice");
        } else {
            out.push(s.to_owned());
        }
    }
    if out.is_empty() {
        item.fail(doc, "a scope that holds label rooms names at least one");
        return None;
    }
    Some(LabelSelection::Rooms(out))
}
