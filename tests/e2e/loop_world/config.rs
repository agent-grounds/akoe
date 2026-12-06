//! The loop world's Akoe configuration: `akoe.toml`, naming the world's
//! `bin/akoe-forge` as the forge every printed block runs (§FS-interfaces.1.1.1),
//! and the two accounts' files, `mail-me` on the test mail servers and `wa-me`
//! on the fake network. Each account takes the `timeout_seconds` the test's
//! [`Options`] set (§FS-interfaces.2.3.1), `mail-me` the senders it allows
//! (§FS-sending.8), and `wa-me` its maximum lease age (§FS-record.3.7.1).

use std::path::Path;

use akoe_testkit::Served;

use super::{OWNER, Options};

/// `akoe.toml` and the two accounts' files.
pub(super) fn akoe_config(
    peers: &Served,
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
        peers.imap.port(),
        peers.smtp.port(),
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
