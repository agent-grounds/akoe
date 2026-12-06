//! What a test scripts a fake account with: commands as the account
//! directory's `commands.jsonl` spells them, one JSON object a line
//! (§AR-testing.4.1). Every fixture is synthetic: example.org and example.com
//! addresses, +1555 numbers, Ana, Bo and Cy (§FS-privacy.3).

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

/// A mail from `from` to the owner, received at `at`.
pub fn mail(id: &str, from: &str, at: &str, words: &str) -> Value {
    json!({
        "native_id": id,
        "author": from,
        "sent_at": at,
        "received_at": at,
        "words": words,
        "attachments": {"kind": "known", "files": []},
        "addressing": {"mentions": []},
        "recipients": {"to": ["owner@example.org"], "cc": [], "bcc": []},
    })
}

/// A mail thread every later read finds, named by `aliases`.
pub fn mailbox(aliases: &[&str], messages: Vec<Value>) -> Value {
    json!({
        "do": "mailbox",
        "conversation": {
            "venue": {"kind": "mail-thread", "aliases": aliases},
            "messages": messages,
        },
    })
}

/// A chat message from `author`, sent at `at`.
pub fn chat(id: &str, author: &str, name: &str, at: &str, words: &str) -> Value {
    json!({
        "native_id": id,
        "author": author,
        "author_name": name,
        "sent_at": at,
        "words": words,
        "attachments": {"kind": "known", "files": []},
        "addressing": {"mentions": []},
    })
}

/// A keeper step.
pub fn step(step: Value) -> Value {
    json!({"do": "step", "step": step})
}

/// A direct chat's venue.
pub fn direct(stream: &str) -> Value {
    json!({"kind": "stream", "id": stream})
}
