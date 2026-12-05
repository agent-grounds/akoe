//! The generated ten-source configuration Akoe's acceptance prints
//! (§FS-interfaces.2.3, §AR-testing.4), for tests at every layer.
//!
//! Its seven first sources are the specs' own, `mail-me` to
//! `discord-ag-rooms` (§AR-forge.5); the last three split the organization's
//! WhatsApp account by ownership, `wa-org-crop`, `wa-org-rhei` and its direct
//! scope (§FS-interfaces.2.2). Every name, address and number is synthetic
//! (§FS-privacy.3).

use std::io;
use std::path::PathBuf;

use crate::layout::{Layout, MAIN_FILE};

/// `akoe.toml` of the fixture.
pub const MAIN: &str = r#"forge = "/usr/bin/akoe-forge"
accounts = ["mail-me", "wa-me", "signal-me", "slack-ag", "discord-ag", "wa-org"]

[identities]
mail = ["owner@example.org"]
whatsapp = ["+15550100"]
signal = ["+15550100"]
slack = ["T024BE7LD/U012AB3CD"]
discord = ["100000000000000001"]
"#;

/// `mail-me.toml`: the owner's IMAP account, reading all delivered mail.
pub const MAIL_ME: &str = r#"network = "mail"
ownership = "own"
senders = ["rhei"]

[mail]
address = "owner@example.org"
imap = { host = "imap.example.org", port = 993 }
smtp = { host = "smtp.example.org", port = 465 }

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#;

/// `wa-me.toml`: the owner's WhatsApp, split into direct chats and groups.
pub const WA_ME: &str = r#"network = "whatsapp"
identity = "+15550100"
quota = "2 GiB"
quota_warning = "90%"

[attention]
"whatsapp:120363000000000010@g.us" = "all"
"whatsapp:120363000000000011@g.us" = "addressed"
"whatsapp:120363000000000012@g.us" = "addressed"

[[scope]]
provider = "wa-me-direct"
name = "direct"
start_date = 2026-11-05
selection = "direct"
excluded = ["15550123@s.whatsapp.net"]

[[scope]]
provider = "wa-me-rooms"
name = "rooms"
start_date = 2026-11-05
selection = "rooms"
"#;

/// `signal-me.toml`: the owner's Signal, unsplit.
pub const SIGNAL_ME: &str = r#"network = "signal"

[[scope]]
provider = "signal-me"
selection = "both"
"#;

/// `slack-ag.toml`: the organization's Slack, split by owner.
pub const SLACK_AG: &str = r#"network = "slack"
ownership = "organization"
replies = false

[attention]
"slack:T024BE7LD/C0123ABCD" = "addressed"

[[scope]]
provider = "slack-ag-direct"
name = "direct"
start_date = 2026-11-05
selection = "direct"

[[scope]]
provider = "slack-ag-rooms"
name = "rooms"
start_date = 2026-11-05
selection = "rooms"
edit_window_days = 7
"#;

/// `discord-ag.toml`: the organization's Discord, its rooms alone.
pub const DISCORD_AG: &str = r#"network = "discord"
ownership = "organization"

[[scope]]
provider = "discord-ag-rooms"
name = "rooms"
selection = "rooms"
"#;

/// `wa-org.toml`: the organization's WhatsApp, +1 555 0199, split between two
/// projects' groups and its direct chats.
pub const WA_ORG: &str = r#"network = "whatsapp"
ownership = "organization"
identity = "+15550199"
senders = ["crop-warden", "rhei"]

[[scope]]
provider = "wa-org-crop"
name = "crop"
project = "crop-warden"
selection = "named"
rooms = ["whatsapp:120363000000000021@g.us"]

[[scope]]
provider = "wa-org-rhei"
name = "rhei"
project = "rhei"
selection = "named"
rooms = ["whatsapp:120363000000000022@g.us"]

[[scope]]
provider = "wa-org-direct"
name = "direct"
selection = "direct"
"#;

/// Every account file of the fixture, by account name, in `akoe.toml`'s order.
pub const ACCOUNTS: [(&str, &str); 6] = [
    ("mail-me", MAIL_ME),
    ("wa-me", WA_ME),
    ("signal-me", SIGNAL_ME),
    ("slack-ag", SLACK_AG),
    ("discord-ag", DISCORD_AG),
    ("wa-org", WA_ORG),
];

/// The ten provider names, in the order the printer prints their blocks.
pub const PROVIDERS: [&str; 10] = [
    "mail-me",
    "wa-me-direct",
    "wa-me-rooms",
    "signal-me",
    "slack-ag-direct",
    "slack-ag-rooms",
    "discord-ag-rooms",
    "wa-org-crop",
    "wa-org-rhei",
    "wa-org-direct",
];

/// The sources the printer proposes private: the personal ones and the
/// organizations' direct scopes (§FS-privacy.5.1).
pub const PRIVATE: [&str; 6] = [
    "mail-me",
    "wa-me-direct",
    "wa-me-rooms",
    "signal-me",
    "slack-ag-direct",
    "wa-org-direct",
];

/// Writes the fixture under `layout`'s configuration directory, answering the
/// files written.
pub fn write_ten_sources(layout: &Layout) -> io::Result<Vec<PathBuf>> {
    let dir = layout.config_dir();
    std::fs::create_dir_all(&dir)?;
    let mut written = Vec::new();
    let main = std::iter::once((MAIN_FILE.trim_end_matches(".toml"), MAIN));
    for (name, text) in main.chain(ACCOUNTS) {
        let path = dir.join(format!("{name}.toml"));
        std::fs::write(&path, text)?;
        written.push(path);
    }
    Ok(written)
}
