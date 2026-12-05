//! Fixtures for the store's tests: a store in a temporary directory, and
//! synthetic messages with example.org addresses and 1555 numbers
//! (§FS-privacy.3, §AR-store).

use std::str::FromStr;

use akoe_model::message::{Addressing, Attachments, ObservedMessage};
use akoe_model::payload::{Identity, Payload};
use akoe_model::{ConversationKey, Generation, OperationKind, StreamId, Timestamp};
use tempfile::TempDir;

use crate::{
    ConversationVenue, Created, NewConversation, NewMessage, NewOperation, Store, Tx, UnitId,
};

/// Parses a fixture value.
pub(crate) fn p<T: FromStr>(s: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    s.parse().unwrap()
}

/// A time, from RFC 3339.
pub(crate) fn at(s: &str) -> Timestamp {
    p(s)
}

/// A store in its own temporary directory, which lives as long as the guard.
pub(crate) fn store() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("mail-me").join(crate::STORE_FILE)).unwrap();
    (dir, s)
}

/// A message from `author` at `when`, with no words.
pub(crate) fn msg(native: &str, author: &str, when: &str) -> ObservedMessage {
    ObservedMessage {
        native_id: p(native),
        author: p(author),
        author_name: None,
        sent_at: at(when),
        received_at: None,
        words: None,
        attachments: Attachments::Unknown,
        addressing: Addressing::default(),
        task: None,
        thread_mark: None,
        recipients: None,
    }
}

/// The same message with words.
pub(crate) fn said(native: &str, author: &str, when: &str, words: &str) -> ObservedMessage {
    ObservedMessage {
        words: Some(words.to_owned()),
        ..msg(native, author, when)
    }
}

/// How a test records a message: inbound, mail-like (no words kept).
pub(crate) fn inbound(m: &ObservedMessage) -> NewMessage<'_> {
    NewMessage {
        message: m,
        mine: false,
        addresses_owner: false,
        keep_words: false,
    }
}

/// The owner's message, words kept as on a kept network.
pub(crate) fn own(m: &ObservedMessage) -> NewMessage<'_> {
    NewMessage {
        message: m,
        mine: true,
        addresses_owner: false,
        keep_words: true,
    }
}

/// An inbound message with its words kept, as on a kept network.
pub(crate) fn kept(m: &ObservedMessage) -> NewMessage<'_> {
    NewMessage {
        keep_words: true,
        ..inbound(m)
    }
}

/// A new mail thread, created at `when`.
pub(crate) fn mail_thread(tx: &Tx<'_>, when: &str) -> (ConversationKey, UnitId) {
    let Created { key, unit } = tx
        .create_conversation(&NewConversation {
            venue: ConversationVenue::MailThread,
            room: None,
            parent_unknown: false,
            first_seen: at(when),
        })
        .unwrap();
    (key, unit.unwrap())
}

/// A stream, such as Ana's WhatsApp chat.
pub(crate) fn stream(tx: &Tx<'_>, id: &str, when: &str) -> ConversationKey {
    tx.create_conversation(&NewConversation {
        venue: ConversationVenue::Stream(p::<StreamId>(id)),
        room: None,
        parent_unknown: false,
        first_seen: at(when),
    })
    .unwrap()
    .key
}

/// A reply to admit on `key` at `generation`.
pub(crate) fn reply(key: ConversationKey, generation: u64, text: &str, when: &str) -> NewOperation {
    NewOperation {
        kind: OperationKind::Reply,
        conversation: key,
        generation: Some(Generation(generation)),
        caller_key: None,
        unit: None,
        payload: Payload::Reply {
            text: text.to_owned(),
        },
        uid: 1000,
        project: None,
        at: at(when),
    }
}

/// The identity hash of a reply's text.
pub(crate) fn reply_hash(text: &str) -> akoe_model::payload::IdentityHash {
    Identity::reply(text).hash()
}
