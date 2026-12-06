//! What a loop test scripts `wa-me`, the fake WhatsApp account, with: the
//! keeper's session and the chat messages it delivers, one JSON command a
//! line in the account's `commands.jsonl` (§FS-record.3.2, §FS-names.1.5).
//! Every number is a +1555 one and every person is Ana, Bo or Cy
//! (§FS-privacy.3).

use std::io::Write;

use akoe_testkit::FakeAccount;
use serde_json::{Value, json};

/// Appends `command` for the fake to apply before its next call.
pub fn send(fake: &FakeAccount, command: Value) {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fake.dir().join("commands.jsonl"))
        .unwrap();
    writeln!(file, "{command}").unwrap();
}

/// The keeper's session stays open, answers on its connection and catches
/// up, so its lease is held (§FS-record.3.2).
pub fn lease(fake: &FakeAccount) {
    send(fake, json!({"do": "keep-open", "open": true}));
    send(fake, step(json!({"kind": "answer"})));
    send(fake, step(json!({"kind": "catch-up"})));
}

/// One more harmless exchange on the session's connection, renewing the
/// lease.
pub fn renew(fake: &FakeAccount) {
    send(fake, step(json!({"kind": "answer"})));
}

/// A keeper step.
pub fn step(step: Value) -> Value {
    json!({"do": "step", "step": step})
}

/// Someone who writes to the owner on WhatsApp.
#[derive(Debug, Clone, Copy)]
pub struct Contact {
    /// Their direct chat.
    pub chat: &'static str,
    /// Their number.
    pub number: &'static str,
    /// Their name.
    pub name: &'static str,
}

/// Ana, +1 555 0142.
pub const ANA: Contact = Contact {
    chat: crate::loop_world::ANA,
    number: "+15550142",
    name: "Ana",
};

/// Bo, +1 555 0143.
pub const BO: Contact = Contact {
    chat: "15550143@s.whatsapp.net",
    number: "+15550143",
    name: "Bo",
};

impl Contact {
    /// Their row in ephor: the first unit of their direct chat.
    pub fn row(&self) -> String {
        format!("wa-me-direct:{}~1", self.chat)
    }
}

/// Ana's message `id` in her direct chat, sent at `at`, saying `words`.
pub fn from_ana(fake: &FakeAccount, id: &str, at: &str, words: &str) {
    from(fake, ANA, id, at, words);
}

/// `who`'s message `id` in their direct chat, sent at `at`, saying `words`.
pub fn from(fake: &FakeAccount, who: Contact, id: &str, at: &str, words: &str) {
    let venue = json!({"kind": "stream", "id": who.chat});
    let message = json!({
        "native_id": id,
        "author": who.number,
        "author_name": who.name,
        "sent_at": at,
        "words": words,
        "attachments": {"kind": "known", "files": []},
        "addressing": {"mentions": []},
    });
    send(
        fake,
        step(json!({"kind": "deliver", "venue": venue, "message": message})),
    );
}
