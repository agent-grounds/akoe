//! The loop world's Akoe configuration: the [`Options`] a test makes a world
//! with, and from them `akoe.toml`, naming the world's `bin/akoe-forge` as
//! the forge every printed block runs (§FS-interfaces.1.1.1), and the two
//! accounts' files, `mail-me` on the test mail servers or the ones
//! [`MailAt`] names and `wa-me` on the fake network. Each account takes the
//! `timeout_seconds` the test's [`Options`] set (§FS-interfaces.2.3.1),
//! `mail-me` the senders it allows (§FS-sending.8), and `wa-me` its maximum
//! lease age (§FS-record.3.7.1).

use std::path::Path;

use akoe_testkit::ImapConfig;

use super::OWNER;

/// Mail servers other than the world's own, which `mail-me` is on instead.
#[derive(Debug, Clone)]
pub struct MailAt {
    /// IMAP over TLS.
    pub imap: u16,
    /// SMTP over TLS.
    pub smtp: u16,
    /// The CA certificate the account trusts, PEM.
    pub ca: String,
}

/// How a world is made.
#[derive(Debug, Clone)]
pub struct Options {
    /// The IMAP server's setup.
    pub imap: ImapConfig,
    /// The chat account's own `timeout_seconds`, where not its network's.
    pub chat_timeout: Option<u32>,
    /// The mail account's own `timeout_seconds`, where not its network's.
    pub mail_timeout: Option<u32>,
    /// The keeper's maximum lease age.
    pub lease_seconds: u32,
    /// The projects `mail-me` lets `akoe send` name with `--as`; none unless
    /// set (§FS-sending.8.1).
    pub senders: &'static [&'static str],
    /// The servers `mail-me` is on, where not the world's own.
    pub mail: Option<MailAt>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            imap: ImapConfig::default(),
            chat_timeout: None,
            mail_timeout: None,
            lease_seconds: 600,
            senders: &[],
            mail: None,
        }
    }
}

/// `akoe.toml` and the two accounts' files, `mail-me` on the servers `at`
/// names, trusting the CA in `ca`.
pub(super) fn akoe_config(
    at: &MailAt,
    ca: &Path,
    forge: &Path,
    options: &Options,
) -> (String, String, String) {
    let main = format!(
        r#"forge = "{}"
accounts = ["mail-me", "wa-me"]

[identities]
mail = ["{OWNER}"]
whatsapp = ["+15550100"]
"#,
        forge.display()
    );
    let timeout = |t: Option<u32>| {
        t.map(|t| format!("timeout_seconds = {t}\n"))
            .unwrap_or_default()
    };
    let mail_timeout = timeout(options.mail_timeout);
    let senders = if options.senders.is_empty() {
        String::new()
    } else {
        format!("senders = {:?}\n", options.senders)
    };
    let mail = format!(
        r#"network = "mail"
{mail_timeout}{senders}
[mail]
address = "{OWNER}"
imap = {{ host = "127.0.0.1", port = {}, tls = "implicit" }}
smtp = {{ host = "127.0.0.1", port = {}, tls = "implicit" }}
ca_file = "{}"

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#,
        at.imap,
        at.smtp,
        ca.display()
    );
    let timeout = timeout(options.chat_timeout);
    let chat = format!(
        r#"network = "whatsapp"
identity = "+15550100"
max_lease_age_seconds = {}
{timeout}
[[scope]]
provider = "wa-me-direct"
name = "direct"
selection = "direct"
"#,
        options.lease_seconds
    );
    (main, mail, chat)
}
