//! What the stream suites script the fake WhatsApp network with, the people,
//! the chats, the group and messages that address the owner natively or not,
//! and how they read an answer back (§FS-names.1.6, §FS-names.4.2). Every
//! person and number is synthetic: Ana, Bo and Cy on +1555 numbers, the group
//! a made-up JID (§FS-privacy.3).

use serde_json::{Value, json};

/// The owner's WhatsApp identity, the one `wa-me` is paired to.
pub const OWNER: &str = "+15550100";
/// The owner's second WhatsApp identity (§FS-names.4.2).
pub const OWNER_TOO: &str = "+15550101";
/// Ana, in a direct chat.
pub const ANA: &str = "+15550142";
/// Ana's chat, the stream of §FS-names.1.1's example.
pub const ANA_CHAT: &str = "15550142@s.whatsapp.net";
/// Bo, in the group and in a direct chat.
pub const BO: &str = "+15550151";
/// Bo's direct chat.
pub const BO_CHAT: &str = "15550151@s.whatsapp.net";
/// Cy, in the group.
pub const CY: &str = "+15550152";
/// The group's stream.
pub const GROUP: &str = "120363000000000011@g.us";
/// The group's room.
pub const ROOM: &str = "whatsapp:120363000000000011@g.us";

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

/// `m`, natively mentioning `whom`.
pub fn mentioning(mut m: Value, whom: &[&str]) -> Value {
    m["addressing"]["mentions"] = json!(whom);
    m
}

/// `m`, a native reply to or quote of `message` by `author`.
pub fn referring(mut m: Value, message: &str, author: &str) -> Value {
    m["addressing"]["refers_to"] = json!({"message": message, "author": author});
    m
}

/// Ana's direct chat.
pub fn ana_chat() -> Value {
    json!({"kind": "stream", "id": ANA_CHAT})
}

/// A direct chat with `id`.
pub fn direct(id: &str) -> Value {
    json!({"kind": "stream", "id": id})
}

/// The group, named Family.
pub fn group() -> Value {
    json!({"kind": "stream", "id": GROUP, "room": ROOM, "name": "Family"})
}

/// The conversation reported as `id`, if any.
pub fn find<'a>(answer: &'a [Value], id: &str) -> Option<&'a Value> {
    answer.iter().find(|c| c["id"] == id)
}

/// The ids an answer reports, in order.
pub fn ids(answer: &[Value]) -> Vec<String> {
    answer
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_owned())
        .collect()
}

/// A conversation's one thread's messages' words, in order.
pub fn words(c: &Value) -> Vec<String> {
    c["threads"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["text"].as_str().unwrap().to_owned())
        .collect()
}

/// The unit `<stream>~<n>`'s reported id.
pub fn unit(stream: &str, n: u32) -> String {
    format!("{stream}~{n}")
}
