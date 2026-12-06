//! The admin socket's commands, run through the built `akoed` and `akoe` as a
//! person runs them with `sudo -u akoe` (§AR-rpc.2, §AR-overview.2,
//! §AR-testing.4.1): retire and purge ([`units`]), resolve, ack-gap and
//! reset-identity ([`record`]), backup, restore and release-restore
//! ([`copies`]), reload ([`reload`]) and mail pairing ([`pair`]), and an
//! account whose store does not open again ([`unopened`]).
//!
//! A record a test needs before `akoed` starts is written into the account's
//! store directly, as a read or a crash would have left it. Every address is
//! under example.org or example.com, and the people are Ana and Bo
//! (§FS-privacy.3).

mod copies;
mod pair;
mod record;
mod reload;
mod units;
mod unopened;

use std::process::Output;

use akoe_model::message::{Addressing, Attachments, ObservedMessage};
use akoe_model::payload::Payload;
use akoe_model::{
    ConversationId, ConversationKey, GapId, Generation, Interval, OperationKind, OperationNumber,
    Timestamp,
};
use akoe_store::{ConversationVenue, NewConversation, NewMessage, NewOperation, Store};
use akoe_testkit::Akoed;

/// `akoe.toml` with `mail-me` alone.
pub const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org"]
"#;

/// `mail-me` reading INBOX, Sent and Archive.
pub const MAIL_ME: &str = r#"network = "mail"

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

/// A daemon configured with `mail-me` on the fake network, not yet started.
pub fn daemon() -> Akoed {
    let d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("mail-me", MAIL_ME)]).unwrap();
    d.fake("mail-me").unwrap();
    d
}

/// A time from RFC 3339.
pub fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}

/// `account`'s store, opened beside or instead of `akoed`.
pub fn store(d: &Akoed, account: &str) -> Store {
    Store::open(&d.store_path(account)).unwrap()
}

/// A supplier's thread on `mail-me` holding one message from Bo, as a read
/// records it; answers its key and its reported id.
pub fn seed_thread(d: &Akoed) -> (ConversationKey, ConversationId) {
    let mut store = store(d, "mail-me");
    let tx = store.begin().unwrap();
    let thread = tx
        .create_conversation(&NewConversation {
            venue: ConversationVenue::MailThread,
            room: None,
            parent_unknown: false,
            first_seen: at("2026-12-01T08:00:00Z"),
        })
        .unwrap();
    let message = ObservedMessage {
        native_id: "<order-12@supplier.example.com>".parse().unwrap(),
        author: "bo@supplier.example.com".parse().unwrap(),
        author_name: None,
        sent_at: at("2026-12-01T08:00:00Z"),
        received_at: Some(at("2026-12-01T08:00:05Z")),
        words: None,
        attachments: Attachments::Unknown,
        addressing: Addressing::default(),
        task: None,
        thread_mark: None,
        recipients: None,
    };
    let new = NewMessage {
        message: &message,
        mine: false,
        addresses_owner: false,
        keep_words: false,
    };
    tx.record_message(thread.key, thread.unit, &new, None)
        .unwrap();
    let reported = tx.units().unwrap()[0].reported.clone();
    tx.commit().unwrap();
    (thread.key, reported)
}

/// Leaves a reply on `key` marked `attempting`, as a daemon killed between
/// the mark and the outcome leaves it; recovery makes it `unknown`
/// (§AR-ledger.4).
pub fn leave_attempting(d: &Akoed, key: ConversationKey) -> OperationNumber {
    let mut store = store(d, "mail-me");
    let tx = store.begin().unwrap();
    let unit = tx.newest_unit(key).unwrap();
    let n = tx
        .admit(&NewOperation {
            kind: OperationKind::Reply,
            conversation: key,
            generation: Some(Generation(0)),
            caller_key: None,
            unit,
            payload: Payload::Reply {
                text: "Ten crates, please.".into(),
            },
            uid: 1000,
            project: None,
            at: at("2026-12-01T09:00:00Z"),
        })
        .unwrap();
    tx.freeze(
        n,
        b"To: bo@supplier.example.com\r\n\r\nTen crates, please.",
        None,
    )
    .unwrap();
    tx.mark_attempting(n, at("2026-12-01T09:00:01Z")).unwrap();
    tx.commit().unwrap();
    n
}

/// A gap from 08:00 to 11:00 on 2026-12-01 in `mail-me`'s record.
pub fn seed_gap(d: &Akoed) -> GapId {
    let mut store = store(d, "mail-me");
    let tx = store.begin().unwrap();
    let interval = Interval {
        from: at("2026-12-01T08:00:00Z"),
        to: at("2026-12-01T11:00:00Z"),
    };
    let id = tx.add_gap(interval, at("2026-12-01T11:05:00Z")).unwrap();
    tx.commit().unwrap();
    id
}

/// What `akoe` printed and how it exited.
pub fn ran(out: &Output) -> (i32, String, String) {
    (
        out.status.code().expect("akoe exits"),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// stdout as JSON.
pub fn json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

/// The log lines that name `account` and start with `what`.
pub fn lines(d: &Akoed, what: &str, account: &str) -> usize {
    let needle = format!("account={account}");
    d.log()
        .lines()
        .filter(|l| l.contains(what) && l.split_whitespace().any(|w| w == needle))
        .count()
}
