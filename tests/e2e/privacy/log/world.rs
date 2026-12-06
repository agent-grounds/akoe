//! The session's world: the owner's mail account on the test kit's IMAP and
//! SMTP servers, with its app password in its secrets directory, and a
//! WhatsApp account on the fake network, every name, address, number and
//! secret one the log is scanned for (§FS-privacy.2.3, §FS-privacy.3).

use akoe_testkit::{Akoed, ImapConfig, Served, SmtpConfig};

/// `akoe.toml`: the owner's mail and WhatsApp.
pub(super) const MAIN: &str = r#"accounts = ["mail-me", "wa-me"]

[identities]
mail = ["owner@example.org"]
whatsapp = ["+15550100"]
"#;

/// `wa-me.toml`, which lets rhei send.
pub(super) const WA_ME: &str = r#"network = "whatsapp"
identity = "+15550100"
senders = ["rhei"]

[[scope]]
provider = "wa-me"
selection = "both"
"#;

/// The owner's mail on the peers and WhatsApp on the fake, not yet started.
pub(super) fn world() -> (Akoed, Served) {
    let imap = ImapConfig {
        secret: "s3cr3t-app-pass".to_owned(),
        ..ImapConfig::default()
    };
    let smtp = SmtpConfig {
        secret: "s3cr3t-app-pass".to_owned(),
        ..SmtpConfig::default()
    };
    let peers = Served::start(imap, smtp);
    for (folder, validity) in [("INBOX", 7), ("Archive", 8), ("Sent", 9)] {
        peers.imap.create(folder, validity);
    }
    let d = Akoed::new().expect("the test binaries are built");
    let ca = d.home().join("ca.pem");
    std::fs::write(&ca, peers.ca.root_pem()).unwrap();
    let mail_me = format!(
        r#"network = "mail"
senders = ["crop-warden"]

[mail]
address = "owner@example.org"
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
    d.write_config(MAIN, &[("mail-me", &mail_me), ("wa-me", WA_ME)])
        .unwrap();
    let secrets = d.secrets_dir("mail-me");
    std::fs::create_dir_all(&secrets).unwrap();
    std::fs::write(secrets.join("secret"), "s3cr3t-app-pass\n").unwrap();
    (d, peers)
}
