//! The send path through the built `akoed`, on the fake network and on test
//! IMAP and SMTP servers: `reply` and `send` admitted, attempted once and
//! recorded, joined and replayed; a reply on a keeper's stream cut into the
//! episode it answered; a restored account's hold and its release; the kill
//! points; the follow-up pass; `settle`; and `operation` (§AR-overview.4.2,
//! §AR-ledger, §AR-forge.3, §AR-forge.6, §AR-testing.4.1, §AR-testing.5).
//!
//! The store is seeded directly, as a read would have left it, since the
//! read path is not what these tests join. Every address is under
//! example.org or example.com and every person is Ana, Bo or Cy.

mod follow_up;
mod headers;
mod joins;
mod kills;
mod mail;
mod operation;
mod reply;
mod reply_to;
mod restart;
mod restore;
mod second;
mod send_key;
mod settle;
mod stop;
mod stream;
mod unpaired;

use std::io::Write;
use std::process::Output;
use std::time::{Duration, Instant};

use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};
use akoe_model::message::{Addressing, Attachments, ObservedMessage};
use akoe_model::{ConversationId, ConversationKey, Generation, ReplyDescriptor, Timestamp};
use akoe_store::{ConversationVenue, NewConversation, NewMessage, Store};
use akoe_testkit::{Akoed, FakeAccount};
use serde_json::{Value, json};

pub const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org"]
"#;

/// `mail-me` on the fake network: an ordinary IMAP account that crop-warden
/// may send on, whose scope reads an archive folder.
pub const MAIL_ME: &str = r#"network = "mail"
senders = ["crop-warden"]

[mail]
address = "owner@example.org"
imap = { host = "imap.example.org" }
smtp = { host = "smtp.example.org" }

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#;

/// The supplier every fixture thread hears from.
pub const SUPPLIER: &str = "orders@supplier.example.org";

/// A daemon with `mail-me` on the fake network, not yet started.
pub fn daemon() -> (Akoed, FakeAccount) {
    daemon_with(MAIL_ME)
}

/// A daemon with `mail-me` configured as `account`, on the fake network.
pub fn daemon_with(account: &str) -> (Akoed, FakeAccount) {
    let d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("mail-me", account)]).unwrap();
    let fake = d.fake("mail-me").unwrap();
    (d, fake)
}

/// A timestamp from RFC 3339.
pub fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}

/// Appends one command to the fake account, as a JSON line.
pub fn command(fake: &FakeAccount, c: Value) {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fake.dir().join("commands.jsonl"))
        .unwrap();
    writeln!(f, "{c}").unwrap();
}

/// The fake's records of kind `kind`, such as `follow-up`.
pub fn records(fake: &FakeAccount, kind: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(fake.dir().join("records.jsonl")).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["record"] == kind)
        .collect()
}

/// Waits up to ten seconds for `done`.
pub fn eventually(what: &str, done: impl FnMut() -> bool) {
    assert!(within(done), "timed out waiting for {what}");
}

/// Whether `done` holds within ten seconds: a wait made while the fake holds
/// a call, so the test releases it before it asserts, rather than leave a
/// thread waiting on it.
pub fn within(mut done: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// A seeded mail thread, as a read would have recorded it.
#[derive(Debug, Clone)]
pub struct Thread {
    /// Its key.
    pub key: ConversationKey,
    /// The id it is reported under.
    pub id: ConversationId,
    /// The account's uuid, which a descriptor names.
    pub descriptor: ReplyDescriptor,
}

impl Thread {
    /// The descriptor ephor holds, as a JSON value.
    pub fn target(&self) -> Value {
        self.descriptor.to_value()
    }
}

/// Seeds a mail thread in `mail-me`'s store with the supplier's messages
/// `natives`, a minute apart from nine, each advancing the generation as the
/// ledger's rule does for a new message (§AR-ledger.5); each has its row in
/// the mail index unless `indexed` is false. The daemon must be stopped.
pub fn thread(d: &Akoed, natives: &[&str], indexed: bool) -> Thread {
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    let uuid = store.read().unwrap().account().unwrap().uuid;
    let tx = store.begin().unwrap();
    let created = tx
        .create_conversation(&NewConversation {
            venue: ConversationVenue::MailThread,
            room: None,
            parent_unknown: false,
            first_seen: at("2026-12-01T09:00:00Z"),
        })
        .unwrap();
    tx.commit().unwrap();
    for (n, native) in natives.iter().enumerate() {
        observe(&mut store, created.key, native, n as u64, indexed);
    }
    let tx = store.read().unwrap();
    let generation = tx.generation(created.key).unwrap();
    let id = tx.conversation(created.key).unwrap().unwrap().reported;
    Thread {
        key: created.key,
        id,
        descriptor: ReplyDescriptor::new(uuid, created.key, generation),
    }
}

/// Records the supplier's message `native` in `key`, `minute` minutes after
/// nine, advancing the generation by one.
pub fn observe(store: &mut Store, key: ConversationKey, native: &str, minute: u64, indexed: bool) {
    let sent = at("2026-12-01T09:00:00Z").plus(Duration::from_secs(60 * minute));
    let message = ObservedMessage {
        native_id: native.parse().unwrap(),
        author: SUPPLIER.parse().unwrap(),
        author_name: None,
        sent_at: sent,
        received_at: Some(sent),
        words: None,
        attachments: Attachments::Unknown,
        addressing: Addressing::default(),
        task: None,
        thread_mark: None,
        recipients: None,
    };
    let tx = store.begin().unwrap();
    let unit = tx.newest_unit(key).unwrap();
    let next = Generation(tx.generation(key).unwrap().0 + 1);
    tx.set_generation(key, next).unwrap();
    let new = NewMessage {
        message: &message,
        mine: false,
        addresses_owner: true,
        keep_words: false,
    };
    tx.record_message(key, unit, &new, Some(next)).unwrap();
    if indexed {
        tx.put_mail_row(&index_row(native, minute as u32 + 1, sent))
            .unwrap();
    }
    tx.commit().unwrap();
}

/// The mail index's row of the supplier's message `native` in INBOX.
pub fn index_row(native: &str, uid: u32, at: Timestamp) -> MailIndexRow {
    MailIndexRow {
        location: MailLocation {
            folder: "INBOX".into(),
            uidvalidity: 7,
            uid,
        },
        headers: MailHeaders {
            message_id: Some(native.parse().unwrap()),
            subject: Some("Seed potatoes".into()),
            from: vec![SUPPLIER.into()],
            to: vec!["owner@example.org".into()],
            ..MailHeaders::default()
        },
        bcc: vec![],
        date: Some(at),
        internal_date: at,
        size: 1200,
        flags: vec![],
        bulk: false,
        list_post: None,
    }
}

/// ephor's forge request for `subcommand` on `mail-me`.
pub fn forge_request(target: Value, text: Option<&str>) -> String {
    let mut r = json!({
        "config": {"provider": "mail-me", "command": "akoe-forge",
                   "account": "mail-me", "scope": "all"},
        "target": target,
    });
    if let Some(t) = text {
        r["text"] = json!(t);
    }
    r.to_string()
}

/// `akoe-forge reply`: its exit code and stdout as JSON, or its stderr.
pub fn forge_reply(d: &Akoed, target: Value, text: &str) -> (i32, Value) {
    let out = d
        .forge(&["reply"], &forge_request(target, Some(text)))
        .unwrap();
    (out.status.code().unwrap_or(-1), stdout_json(&out))
}

/// Stdout as JSON, or the text as a JSON string where it is not JSON.
pub fn stdout_json(out: &Output) -> Value {
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(&text)
        .unwrap_or_else(|_| json!({"stdout": text, "stderr": String::from_utf8_lossy(&out.stderr)}))
}

/// `akoe send` as crop-warden under `key`, with `body`: exit and JSON.
pub fn akoe_send(d: &Akoed, key: &str, to: &str, body: &str) -> (i32, Value) {
    let file = d.home().join(format!("body-{key}.txt"));
    std::fs::write(&file, body).unwrap();
    let out = d
        .akoe(
            &[
                "send",
                "--account",
                "mail-me",
                "--as",
                "crop-warden",
                "--key",
                key,
                "--to",
                to,
                "--subject",
                "Seed potatoes",
                "--body-file",
                file.to_str().unwrap(),
            ],
            None,
        )
        .unwrap();
    (out.status.code().unwrap_or(-1), stdout_json(&out))
}

/// `akoe operation` by `which`, a number or `--key <key>`: exit and JSON.
pub fn akoe_operation(d: &Akoed, which: &[&str]) -> (i32, Value) {
    let mut args = vec!["operation", "--account", "mail-me"];
    args.extend_from_slice(which);
    let out = d.akoe(&args, None).unwrap();
    (out.status.code().unwrap_or(-1), stdout_json(&out))
}

/// Asserts the log carries no words, address or subject (§AR-overview.6).
pub fn log_is_clean(d: &Akoed, words: &[&str]) {
    let log = d.log();
    for w in words
        .iter()
        .chain(&["example.org", "example.com", "Seed potatoes"])
    {
        assert!(!log.contains(w), "the log carries {w:?}:\n{log}");
    }
}
