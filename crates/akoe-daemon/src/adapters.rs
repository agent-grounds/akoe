//! Choosing an account's adapter by its network (§AR-crates.1.1,
//! §AR-networks.1).
//!
//! A mail account runs on `akoe-net-mail`, with its secret read from its
//! secrets directory (§FS-privacy.2.1). An `akoed` built with the
//! `fake-network` feature runs an account on `akoe-net-fake` instead when the
//! account's fake directory exists: the fake follows it, applying the commands
//! a test appends and appending what it saw (§AR-testing.4.1), and reads the
//! daemon's monotonic clock; a fake mail account with no SMTP server cannot
//! send, as a real one cannot (§FS-sending.8). Any other network has no adapter in this build
//! and starts with none, so its sources fail naming why.

use std::path::{Path, PathBuf};
use std::time::Duration;

use akoe_config::{Layout, MailAuth, Tls};
use akoe_model::{AccountName, Network, Timestamp};
use akoe_net::{AdapterSet, NetworkFacts};
use akoe_net_mail::{
    Endpoint, Login, MailAdapter, MailFolders, MailSettings, Secret, Security, Server, Trust,
};
use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject;

/// The file in an account's secrets directory holding its app password or
/// OAuth token, written by `akoe pair` (§FS-privacy.1).
pub const SECRET_FILE: &str = "secret";

/// The directory under the home where a fake account's directory lives, one
/// per account, named after it (§AR-testing.4.1).
pub const FAKE_DIR: &str = "fake";

/// How long one mail network step may take before it counts as unfinished.
pub const MAIL_STEP_TIMEOUT: Duration = Duration::from_secs(20);

/// The name the mail adapter gives in `EHLO`, which names no host of the owner's.
pub const HELLO_NAME: &str = "localhost";

/// An account's adapter, as its actor holds it.
pub struct Built {
    /// The capabilities; empty where the account has no adapter now.
    pub set: AdapterSet,
    /// Its network's facts, where an adapter states them.
    pub facts: Option<NetworkFacts>,
    /// Why the account has no adapter, where it has none.
    pub missing: Option<String>,
    /// The fake network, where the account runs on one.
    #[cfg(feature = "fake-network")]
    pub fake: Option<akoe_net_fake::FakeNetwork>,
}

impl Built {
    fn none(why: impl Into<String>) -> Self {
        Self {
            set: AdapterSet::default(),
            facts: None,
            missing: Some(why.into()),
            #[cfg(feature = "fake-network")]
            fake: None,
        }
    }

    fn of(set: AdapterSet) -> Self {
        Self {
            facts: set.facts(),
            set,
            missing: None,
            #[cfg(feature = "fake-network")]
            fake: None,
        }
    }
}

/// What `network` is known to be with no adapter to state it: mail's facts,
/// as an account with nothing to send on, so admission still runs its lookup
/// and refuses anything new at the Allowed step (§AR-ledger.2 step 1, step 7),
/// and `akoe config show` still states mail's line of §FS-record.6.3. None for
/// a network this build has no adapter for.
pub fn facts_without_adapter(network: Network) -> Option<NetworkFacts> {
    match network {
        Network::Mail => Some(NetworkFacts {
            can_send: false,
            ..NetworkFacts::mail(false)
        }),
        _ => None,
    }
}

/// The fake directory of `account` under `layout`'s home.
pub fn fake_dir(layout: &Layout, account: &AccountName) -> PathBuf {
    layout.home().join(FAKE_DIR).join(account.as_str())
}

/// The adapter of `account`, chosen by its network.
pub fn build(layout: &Layout, account: &akoe_config::Account, now: Timestamp) -> Built {
    #[cfg(feature = "fake-network")]
    {
        let dir = fake_dir(layout, &account.name);
        if dir.is_dir() {
            let can_send = account.network != Network::Mail || settings_can_send(account);
            return fake(account.network, &dir, now, can_send);
        }
    }
    let _ = now;
    match account.network {
        Network::Mail => mail(layout, account),
        other => Built::none(format!("no {} adapter in this build", other.as_str())),
    }
}

#[cfg(feature = "fake-network")]
fn fake(network: Network, dir: &Path, now: Timestamp, can_send: bool) -> Built {
    let net = akoe_net_fake::FakeNetwork::for_network(network, now);
    net.script().clock = akoe_net_fake::Clock::Real(crate::clock::mono_now);
    net.script().facts.can_send &= can_send;
    net.follow(dir);
    let mut built = Built::of(net.adapter_set());
    built.fake = Some(net);
    built
}

fn mail(layout: &Layout, account: &akoe_config::Account) -> Built {
    if account.mail.is_none() {
        return Built::none("no [mail] table");
    }
    let path = layout.secrets_dir(&account.name).join(SECRET_FILE);
    let secret = match std::fs::read_to_string(&path) {
        Ok(s) => s.trim_end_matches(['\r', '\n']).to_owned(),
        Err(_) => return Built::none("not paired: no secret"),
    };
    let settings = match mail_settings(account, secret) {
        Ok(s) => s,
        Err(why) => return Built::none(why),
    };
    let can_send = settings_can_send(account);
    let mut set = MailAdapter::new(settings).into_set();
    if !can_send {
        // An account with no SMTP server cannot send (§FS-sending.8).
        set.sender = None;
    }
    let mut built = Built::of(set);
    if let Some(facts) = built.facts.as_mut() {
        facts.can_send = can_send;
    }
    built
}

fn settings_can_send(account: &akoe_config::Account) -> bool {
    account.mail.as_ref().is_some_and(|m| m.smtp.is_some())
}

/// The mail adapter's settings for `account` with `secret`, its app password
/// or OAuth token: the TLS trust its `ca_file` adds, its servers, and the
/// folders its scopes read. `pair` checks a password the person typed with
/// them before it stores it (§FS-privacy.1).
pub fn mail_settings(
    account: &akoe_config::Account,
    secret: String,
) -> Result<MailSettings, &'static str> {
    let Some(cfg) = &account.mail else {
        return Err("no [mail] table");
    };
    let trust = match &cfg.ca_file {
        None => Trust::WebPki,
        Some(file) => match roots(file) {
            // Added to the Mozilla roots, never in their place (§FS-privacy.1.1).
            Some(roots) => Trust::Added(roots),
            None => return Err("ca_file holds no certificate"),
        },
    };
    let scopes: Vec<_> = account.sources.iter().map(|s| s.scope.clone()).collect();
    Ok(MailSettings {
        imap: endpoint(&cfg.imap),
        smtp: cfg
            .smtp
            .as_ref()
            .map_or_else(|| endpoint(&cfg.imap), endpoint),
        login: Login {
            user: cfg.login.clone(),
            secret: match cfg.auth {
                MailAuth::AppPassword => Secret::AppPassword(secret),
                MailAuth::OAuth => Secret::OAuth(secret),
            },
        },
        trust,
        timeout: MAIL_STEP_TIMEOUT,
        folders: MailFolders::from_scopes(&scopes),
        // Every scope carries the owner's identities on the network.
        owner: scopes.first().map(|s| s.owner.clone()).unwrap_or_default(),
        server: if cfg.gmail {
            Server::Gmail
        } else {
            Server::Imap
        },
        hello_name: HELLO_NAME.to_owned(),
    })
}

fn endpoint(s: &akoe_config::MailServer) -> Endpoint {
    Endpoint {
        host: s.host.clone(),
        port: s.port,
        security: match s.tls {
            Tls::Implicit => Security::Implicit,
            Tls::StartTls => Security::StartTls,
        },
    }
}

/// The certificates of a PEM file, each in DER.
fn roots(file: &Path) -> Option<Vec<Vec<u8>>> {
    let pem = std::fs::read(file).ok()?;
    let roots: Vec<Vec<u8>> = CertificateDer::pem_slice_iter(&pem)
        .filter_map(Result::ok)
        .map(|c| c.as_ref().to_vec())
        .collect();
    (!roots.is_empty()).then_some(roots)
}
