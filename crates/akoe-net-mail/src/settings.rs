//! What the mail adapter needs to reach one account: its IMAP and SMTP
//! servers, how each is secured, the login, the roots it trusts, and the
//! folders settle works in (§AR-networks.4, §FS-privacy.1).
//!
//! There is no plaintext choice: every mail connection is TLS, implicit or by
//! `STARTTLS`, with the server's certificate verified (§FS-privacy.1). A test
//! trusts its own CA by [`Trust::Roots`]; an account trusts the Mozilla roots,
//! and those its `ca_file` adds to them by [`Trust::Added`].

use std::fmt;
use std::time::Duration;

use akoe_model::PersonId;
use akoe_model::scope::{NetworkScope, Scope};

/// How a connection is secured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    /// TLS from the first byte: IMAP on 993, SMTP on 465.
    Implicit,
    /// Plain until `STARTTLS`; a server that does not offer it is refused
    /// before any credential is sent.
    StartTls,
}

/// One server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// Its host name, which its certificate must name.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// How the connection is secured.
    pub security: Security,
}

/// The account's credential, which never reaches a log (§FS-privacy.2.3).
#[derive(Clone, PartialEq, Eq)]
pub enum Secret {
    /// An app password, sent by `LOGIN` and SMTP `AUTH PLAIN`.
    AppPassword(String),
    /// An OAuth access token, sent by `XOAUTH2`.
    OAuth(String),
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Secret::AppPassword(_) => f.write_str("AppPassword(***)"),
            Secret::OAuth(_) => f.write_str("OAuth(***)"),
        }
    }
}

impl Secret {
    /// The secret itself.
    pub fn expose(&self) -> &str {
        match self {
            Secret::AppPassword(s) | Secret::OAuth(s) => s,
        }
    }
}

/// The login of both servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    /// The user name, usually the account's address.
    pub user: String,
    /// The credential.
    pub secret: Secret,
}

/// The roots a server's certificate must chain to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trust {
    /// The Mozilla roots `webpki-roots` carries.
    WebPki,
    /// These roots alone, each in DER, such as a test CA's.
    Roots(Vec<Vec<u8>>),
    /// The Mozilla roots and these, each in DER, such as a private server's
    /// CA an account's `ca_file` adds (§FS-privacy.1.1).
    Added(Vec<Vec<u8>>),
}

/// The kind of server, where it changes what the adapter may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Server {
    /// An ordinary IMAP server: no labels, settle by `MOVE`.
    Imap,
    /// Gmail: files submitted mail itself and has labels; settle waits for a
    /// Gmail test account (§FS-interfaces.3.3).
    Gmail,
}

/// The folders settle works in, from the account's declared scopes, which are
/// the folders its reads list (§AR-networks.4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailFolders {
    /// The incoming folders any scope reads.
    pub incoming: Vec<String>,
    /// The Sent folder Akoe files into, the first `sent` a mail scope
    /// declares, which every scope reads (§FS-record.7.3).
    pub sent: Option<String>,
    /// Every other `sent` a mail scope declares, in order: the scope that
    /// declares one reads it beside the Sent folder Akoe files into, so it is
    /// a declared folder too, and a copy there is the owner's (§FS-record.7.3,
    /// §AR-networks.4.1).
    pub other_sent: Vec<String>,
    /// Every scope's archive folder, in order; settle moves a thread into the
    /// one of the request's own scope (§FS-interfaces.3.3.1), and every
    /// scope's read lists them all (§AR-networks.4.1).
    pub archives: Vec<String>,
}

impl MailFolders {
    /// The folders in the order a read lists them: the incoming ones as
    /// declared, the archives, then every Sent folder a scope reads, each once
    /// (§AR-networks.4 step 2).
    pub fn reading_order(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        let all = self
            .incoming
            .iter()
            .chain(&self.archives)
            .chain(self.sents());
        for f in all {
            if !out.contains(&f.as_str()) {
                out.push(f);
            }
        }
        out
    }

    /// Every Sent folder a scope reads: the one Akoe files into, then every
    /// other a scope declares (§FS-record.7.3).
    pub fn sents(&self) -> impl Iterator<Item = &String> {
        self.sent.iter().chain(&self.other_sent)
    }

    /// Whether `folder` is a Sent folder a scope reads, whose copy of a
    /// message speaks for it (§AR-networks.4.1).
    pub fn is_sent(&self, folder: &str) -> bool {
        self.sents().any(|s| s == folder)
    }

    /// The folders every mail scope of an account reads, in order.
    pub fn from_scopes(scopes: &[Scope]) -> Self {
        let mut out = Self::default();
        for scope in scopes {
            let NetworkScope::Mail(m) = &scope.network else {
                continue;
            };
            for f in &m.folders {
                if !out.incoming.contains(f) {
                    out.incoming.push(f.clone());
                }
            }
            if let Some(s) = m.sent.as_ref().filter(|s| !out.is_sent(s)) {
                match out.sent {
                    None => out.sent = Some(s.clone()),
                    Some(_) => out.other_sent.push(s.clone()),
                }
            }
            if let Some(a) = m.archive.as_ref().filter(|a| !out.archives.contains(a)) {
                out.archives.push(a.clone());
            }
        }
        out
    }
}

/// Everything the adapter needs for one account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailSettings {
    /// The IMAP server.
    pub imap: Endpoint,
    /// The SMTP submission server.
    pub smtp: Endpoint,
    /// The login of both.
    pub login: Login,
    /// The roots certificates must chain to.
    pub trust: Trust,
    /// How long one network step may take before it counts as unfinished.
    pub timeout: Duration,
    /// The folders settle works in.
    pub folders: MailFolders,
    /// The owner's identities, whose copy of a message speaks for it where
    /// it is read outside an observation (§AR-networks.4.1).
    pub owner: Vec<PersonId>,
    /// The kind of server.
    pub server: Server,
    /// The name the client gives in `EHLO`.
    pub hello_name: String,
}

impl MailSettings {
    /// Whether the server files submitted mail into Sent itself, so no Sent
    /// filing is owed after acceptance (§FS-sending.11).
    pub fn files_sent_itself(&self) -> bool {
        self.server == Server::Gmail
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::ScopeName;
    use akoe_model::scope::{LabelSelection, MailScope, MailSelection, ScopeVersion};

    #[test]
    fn a_secret_never_prints() {
        let s = Secret::AppPassword("hunter2".into());
        assert_eq!(format!("{s:?}"), "AppPassword(***)");
        assert_eq!(s.expose(), "hunter2");
    }

    fn mail_scope(folders: &[&str], sent: Option<&str>, archive: Option<&str>) -> Scope {
        Scope {
            name: ScopeName::all(),
            version: ScopeVersion(1),
            start_date: None,
            owner: vec![],
            network: NetworkScope::Mail(MailScope {
                folders: folders.iter().map(|f| (*f).to_owned()).collect(),
                sent: sent.map(str::to_owned),
                archive: archive.map(str::to_owned),
                selection: MailSelection::AllDelivered,
                excluded_senders: vec![],
                labels: LabelSelection::Any,
            }),
        }
    }

    #[test]
    fn the_folders_come_from_every_mail_scope() {
        let scope = |folders: &[&str], archive| mail_scope(folders, Some("Sent"), archive);
        let f = MailFolders::from_scopes(&[
            scope(&["INBOX"], None),
            scope(&["INBOX", "Suppliers"], Some("Archive")),
            scope(&["INBOX"], Some("Archive/Sourcing")),
            scope(&["INBOX"], Some("Archive")),
        ]);
        assert_eq!(f.incoming, vec!["INBOX", "Suppliers"]);
        assert_eq!(f.archives, vec!["Archive", "Archive/Sourcing"]);
        assert_eq!(f.sent.as_deref(), Some("Sent"));
        // §AR-networks.4 step 2: incoming, the archives, then Sent.
        let order = ["INBOX", "Suppliers", "Archive", "Archive/Sourcing", "Sent"];
        assert_eq!(f.reading_order(), order);
    }

    #[test]
    fn every_scopes_own_sent_is_read_and_the_first_is_filed_into() {
        // §AR-networks.4: the folders the account's mail scopes read, a scope's own `sent`
        // included, so a copy there is neither passed over nor taken for gone.
        let f = MailFolders::from_scopes(&[
            mail_scope(&["INBOX"], None, Some("Archive")),
            mail_scope(&["INBOX"], Some("Sent"), None),
            mail_scope(&["INBOX"], Some("Sent/Sourcing"), None),
            mail_scope(&["INBOX"], Some("Sent"), None),
        ]);
        assert_eq!(f.sent.as_deref(), Some("Sent"), "the first `sent` declared");
        assert_eq!(f.other_sent, ["Sent/Sourcing"]);
        let order = ["INBOX", "Archive", "Sent", "Sent/Sourcing"];
        assert_eq!(f.reading_order(), order);
        assert!(f.is_sent("Sent") && f.is_sent("Sent/Sourcing"));
        assert!(!f.is_sent("INBOX") && !f.is_sent("Archive"));
    }

    #[test]
    fn every_sent_a_scope_declares_is_read_after_the_one_akoe_files_into() {
        // §AR-networks.4.1: a scope lists its own `sent` beside the one Akoe files into, so
        // each is a declared folder, and a copy there is the owner's.
        let scope = |sent: Option<&str>| mail_scope(&["INBOX"], sent, None);
        let f = MailFolders::from_scopes(&[
            scope(None),
            scope(Some("Sent")),
            scope(Some("Sent/Sourcing")),
            scope(Some("Sent")),
        ]);
        assert_eq!(f.sent.as_deref(), Some("Sent"));
        assert_eq!(f.other_sent, ["Sent/Sourcing"]);
        assert_eq!(f.reading_order(), ["INBOX", "Sent", "Sent/Sourcing"]);
        assert!(f.is_sent("Sent") && f.is_sent("Sent/Sourcing") && !f.is_sent("INBOX"));
    }
}
