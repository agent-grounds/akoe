//! Writes an account's file back, as `akoed` records what `akoe pair` verified
//! and the scope the person confirmed (§AR-rpc.2, §FS-record.7).
//!
//! The file is written whole, in one fixed layout, so loading it gives back
//! the same account; comments a person added are not kept. It is replaced in
//! one rename, so a reader never sees half a file. Nothing secret is in it
//! (§FS-privacy.1).

use std::fmt::Write as _;
use std::io;
use std::path::PathBuf;

use akoe_model::AttentionMode;
use akoe_model::scope::{
    ChatScope, ChatSelection, LabelSelection, MailScope, MailSelection, NetworkScope,
};

use crate::account::{Account, Ownership};
use crate::layout::Layout;
use crate::mail::MailServer;
use crate::scopes::Source;

/// A TOML string, escaped.
fn q(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

fn list<T: AsRef<str>>(items: &[T]) -> String {
    let inner: Vec<String> = items.iter().map(|i| q(i.as_ref())).collect();
    format!("[{}]", inner.join(", "))
}

fn server(s: &MailServer) -> String {
    format!(
        "{{ host = {}, port = {}, tls = {} }}",
        q(&s.host),
        s.port,
        q(s.tls.as_str())
    )
}

impl Account {
    /// The account's file, as [`crate::Config::load`] reads it back.
    pub fn to_toml(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(o, "network = {}", q(self.network.as_str()));
        if self.ownership != Ownership::Own {
            let _ = writeln!(o, "ownership = {}", q(self.ownership.as_str()));
        }
        if let Some(id) = &self.identity {
            let _ = writeln!(o, "identity = {}", q(id.as_str()));
        }
        let _ = writeln!(o, "replies = {}", self.replies);
        if !self.senders.is_empty() {
            let _ = writeln!(o, "senders = {}", list(&self.senders));
        }
        if let Some(quota) = &self.quota {
            let _ = writeln!(o, "quota = {}", quota.bytes);
            if let Some(w) = quota.warning {
                let _ = writeln!(o, "quota_warning = {w}");
            }
        }
        let numbers = [
            ("expiry_warning_days", self.expiry_warning_days),
            ("max_lease_age_seconds", self.max_lease_age_seconds),
            ("timeout_seconds", self.timeout_seconds),
            ("quiet_hours", self.quiet_hours),
        ];
        for (key, value) in numbers {
            if let Some(v) = value {
                let _ = writeln!(o, "{key} = {v}");
            }
        }
        if let Some(m) = &self.mail {
            let _ = writeln!(o, "\n[mail]\naddress = {}", q(&m.address));
            if m.login != m.address {
                let _ = writeln!(o, "login = {}", q(&m.login));
            }
            let _ = writeln!(o, "auth = {}", q(m.auth.as_str()));
            let _ = writeln!(o, "gmail = {}", m.gmail);
            let _ = writeln!(o, "imap = {}", server(&m.imap));
            if let Some(s) = &m.smtp {
                let _ = writeln!(o, "smtp = {}", server(s));
            }
            if let Some(ca) = &m.ca_file {
                let _ = writeln!(o, "ca_file = {}", q(&ca.to_string_lossy()));
            }
        }
        if !self.attention.is_empty() {
            o.push_str("\n[attention]\n");
            for r in &self.attention {
                let _ = writeln!(o, "{} = {}", q(&r.room.to_string()), q(mode(r.mode)));
            }
        }
        for s in &self.sources {
            source(&mut o, s);
        }
        o
    }
}

fn mode(m: AttentionMode) -> &'static str {
    match m {
        AttentionMode::All => "all",
        AttentionMode::Addressed => "addressed",
        AttentionMode::None => "none",
    }
}

fn source(o: &mut String, s: &Source) {
    let _ = writeln!(o, "\n[[scope]]\nprovider = {}", q(s.provider.as_str()));
    let _ = writeln!(o, "name = {}", q(s.scope.name.as_str()));
    if let Some(p) = &s.project {
        let _ = writeln!(o, "project = {}", q(p.as_str()));
    }
    if let Some(d) = s.scope.start_date {
        let _ = writeln!(o, "start_date = {d}");
    }
    match &s.scope.network {
        NetworkScope::Mail(m) => mail_scope(o, m),
        NetworkScope::Chat(c) => chat_scope(o, c),
    }
}

fn mail_scope(o: &mut String, m: &MailScope) {
    let _ = writeln!(o, "folders = {}", list(&m.folders));
    for (key, folder) in [("sent", &m.sent), ("archive", &m.archive)] {
        if let Some(f) = folder {
            let _ = writeln!(o, "{key} = {}", q(f));
        }
    }
    let selection = match m.selection {
        MailSelection::Filtered => "filtered",
        MailSelection::AllDelivered => "all-delivered",
    };
    let _ = writeln!(o, "selection = {}", q(selection));
    if !m.excluded_senders.is_empty() {
        let _ = writeln!(o, "excluded_senders = {}", list(&m.excluded_senders));
    }
    match &m.labels {
        LabelSelection::Any => {}
        LabelSelection::NoRoom => o.push_str("labels = \"none\"\n"),
        LabelSelection::Rooms(ls) => {
            let _ = writeln!(o, "labels = {}", list(ls));
        }
    }
}

fn chat_scope(o: &mut String, c: &ChatScope) {
    let word = match &c.selection {
        ChatSelection::Direct => "direct",
        ChatSelection::Rooms => "rooms",
        ChatSelection::Both => "both",
        ChatSelection::Named { .. } => "named",
    };
    let _ = writeln!(o, "selection = {}", q(word));
    if let ChatSelection::Named { direct, rooms } = &c.selection {
        if !direct.is_empty() {
            let _ = writeln!(o, "direct = {}", list(direct));
        }
        if !rooms.is_empty() {
            let spelled: Vec<String> = rooms.iter().map(ToString::to_string).collect();
            let _ = writeln!(o, "rooms = {}", list(&spelled));
        }
    }
    if !c.excluded.is_empty() {
        let _ = writeln!(o, "excluded = {}", list(&c.excluded));
    }
    if let Some(n) = c.edit_window_days {
        let _ = writeln!(o, "edit_window_days = {n}");
    }
}

impl Layout {
    /// Writes `account`'s file under the configuration directory, replacing
    /// the old one in one rename, and answers its path.
    pub fn write_account(&self, account: &Account) -> io::Result<PathBuf> {
        let dir = self.config_dir();
        std::fs::create_dir_all(&dir)?;
        let path = self.account_file(&account.name);
        let tmp = dir.join(format!(".{}.toml.tmp", account.name));
        std::fs::write(&tmp, account.to_toml())?;
        std::fs::rename(&tmp, &path)?;
        Ok(path)
    }
}
