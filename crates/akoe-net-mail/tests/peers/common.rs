//! What every test against the scripted peers sets up: the peers over a test
//! CA, the adapter's settings for them, a mail scope and an empty read cache
//! (§AR-testing.3, §FS-privacy.3).

use std::time::Duration;

use akoe_model::scope::{LabelSelection, MailScope, MailSelection, NetworkScope, ScopeVersion};
use akoe_model::{CalendarDate, PersonId, Scope, ScopeName};
use akoe_net::cache::ReadCache;
use akoe_net::observation::{Observation, ReadFailure};
use akoe_net::{Reader, Settler};
use akoe_net_fake::MemoryCache;
use akoe_net_mail::{
    Endpoint, Login, MailAdapter, MailFolders, MailSettings, Secret, Security, Server, Trust,
};
use akoe_testkit::{CommandLog, ImapConfig, ImapPeer, SmtpConfig, SmtpPeer, TestCa};

pub const OWNER: &str = "owner@example.org";
pub const SECRET: &str = "app-password";

/// The peers and the CA that signs them.
pub struct World {
    pub ca: TestCa,
    pub imap: ImapPeer,
    pub smtp: SmtpPeer,
}

impl World {
    /// Peers on implicit TLS, with `INBOX`, `Archive` and `Sent`.
    pub async fn new() -> Self {
        Self::with(ImapConfig::default(), SmtpConfig::default()).await
    }

    /// Peers configured as given.
    pub async fn with(imap: ImapConfig, smtp: SmtpConfig) -> Self {
        let ca = TestCa::new();
        let imap = ImapPeer::start(&ca, imap).await;
        let smtp = SmtpPeer::start(&ca, smtp).await;
        for (f, v) in [("INBOX", 7), ("Archive", 8), ("Sent", 9)] {
            imap.create(f, v);
        }
        Self { ca, imap, smtp }
    }

    /// Settings that reach the peers and trust the test CA alone.
    pub fn settings(&self) -> MailSettings {
        let endpoint = |port, security| Endpoint {
            host: "127.0.0.1".to_owned(),
            port,
            security,
        };
        MailSettings {
            imap: endpoint(self.imap.port(), Security::Implicit),
            smtp: endpoint(self.smtp.port(), Security::Implicit),
            login: Login {
                user: OWNER.to_owned(),
                secret: Secret::AppPassword(SECRET.to_owned()),
            },
            trust: Trust::Roots(vec![self.ca.root_der()]),
            timeout: Duration::from_secs(5),
            folders: MailFolders {
                incoming: vec!["INBOX".to_owned()],
                sent: Some("Sent".to_owned()),
                other_sent: vec![],
                archives: vec!["Archive".to_owned()],
            },
            owner: vec![OWNER.parse().unwrap()],
            server: Server::Imap,
            hello_name: "client.example.org".to_owned(),
        }
    }

    /// The adapter for these peers.
    pub fn adapter(&self) -> MailAdapter {
        MailAdapter::new(self.settings())
    }

    /// The IMAP peer's log.
    pub fn log(&self) -> CommandLog {
        self.imap.log()
    }
}

/// The filtered mail scope over `INBOX`, the archive and Sent, from `start`.
pub fn scope(start: Option<&str>, selection: MailSelection) -> Scope {
    Scope {
        name: ScopeName::all(),
        version: ScopeVersion(1),
        start_date: start.map(|s| s.parse::<CalendarDate>().unwrap()),
        owner: vec![OWNER.parse::<PersonId>().unwrap()],
        network: NetworkScope::Mail(MailScope {
            folders: vec!["INBOX".to_owned()],
            sent: Some("Sent".to_owned()),
            archive: Some("Archive".to_owned()),
            selection,
            excluded_senders: vec!["bot@example.com".to_owned()],
            labels: LabelSelection::Any,
        }),
    }
}

/// One `observe` with `cache`.
pub async fn observe(
    w: &World,
    scope: &Scope,
    cache: &mut dyn ReadCache,
) -> Result<Observation, ReadFailure> {
    w.adapter().reader.observe(scope, cache).await
}

/// One `observe` with an empty cache.
pub async fn observe_fresh(w: &World, scope: &Scope) -> Result<Observation, ReadFailure> {
    observe(w, scope, &mut MemoryCache::default()).await
}

/// One settle with a fresh adapter.
pub async fn settle(w: &World, t: &akoe_net::ThreadRef) -> akoe_net::Settle {
    w.adapter().settler.settle(t).await
}

/// Every command that would change the mailbox or mark a message read; an
/// observation issues none (§AR-networks.4).
pub fn changes(log: &CommandLog) -> Vec<String> {
    log.lines()
        .into_iter()
        .filter(|l| {
            let u = l.to_ascii_uppercase();
            [
                "SELECT",
                "STORE",
                "UID STORE",
                "EXPUNGE",
                "UID EXPUNGE",
                "APPEND",
                "MOVE",
            ]
            .iter()
            .any(|p| u.starts_with(p))
                || u.starts_with("UID MOVE")
                || u.starts_with("COPY")
                || u.starts_with("UID COPY")
                || ((u.starts_with("FETCH") || u.starts_with("UID FETCH"))
                    && akoe_testkit::imap::fetch_marks_seen(l))
        })
        .collect()
}
