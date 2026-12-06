//! The `akoe:attention` answer: `akoed`'s `attention` items turned into
//! ephor's custom-status envelope, and nothing decided here (§AR-forge.7,
//! §FS-interfaces.8).
//!
//! While anything is listed the envelope carries one matter, `akoe:attention`,
//! first and only, with `needs_response` true while any item but a receipt is
//! listed. Its `time` is when an item last joined or left the list, its title
//! the count of what asks for the person and the first such item's diagnosis,
//! and its items are `akoed`'s as they stand. With nothing listed it is
//! `{"v": 1, "matters": []}`, which ends the row. Nothing in it names a
//! message's words or subject.

use serde::Serialize;

use akoe_model::Timestamp;
use akoe_rpc::answer_read::{AttentionAnswer, AttentionItem, AttentionWhat};

/// The matter's key, which ephor makes the row's id.
pub const KEY: &str = "akoe:attention";

/// The envelope `$EPHOR_ANSWER` receives (ephor's answer schema, v1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Envelope {
    /// Always 1.
    pub v: u32,
    /// Whether the row asks for the owner; absent with no matter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_response: Option<bool>,
    /// `akoe:attention` alone, or nothing.
    pub matters: Vec<Matter>,
}

/// The one matter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Matter {
    /// `akoe:attention`.
    pub key: &'static str,
    /// `status`.
    pub kind: &'static str,
    /// The count of what asks and the first one's diagnosis.
    pub title: String,
    /// `attention`.
    pub state: &'static str,
    /// When an item last joined or left the list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<Timestamp>,
    /// The items.
    pub data: Data,
}

/// The matter's data: `akoed`'s items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Data {
    /// The items, as `akoed` answered them.
    pub items: Vec<AttentionItem>,
}

/// The envelope for `akoed`'s answer.
pub fn envelope(answer: AttentionAnswer) -> Envelope {
    if answer.items.is_empty() {
        return Envelope {
            v: 1,
            needs_response: None,
            matters: vec![],
        };
    }
    let needs = answer.needs_response();
    // akoed answers when the list last changed; an older akoed that does not
    // is read by its newest item's start.
    let time = answer
        .changed_at
        .or_else(|| answer.items.iter().map(|i| i.since).max());
    Envelope {
        v: 1,
        needs_response: Some(needs),
        matters: vec![Matter {
            key: KEY,
            kind: "status",
            title: title(&answer.items),
            state: "attention",
            time,
            data: Data {
                items: answer.items,
            },
        }],
    }
}

/// `Akoe: <n> need(s) you: <first asking item's diagnosis>`, or, with only
/// receipts listed, `Akoe: nothing needs you: <first item's>`.
pub fn title(items: &[AttentionItem]) -> String {
    let asking: Vec<&AttentionItem> = items.iter().filter(|i| i.asks).collect();
    match asking.first() {
        Some(first) => {
            let verb = if asking.len() == 1 { "needs" } else { "need" };
            format!("Akoe: {} {verb} you: {}", asking.len(), diagnosis(first))
        }
        None => match items.first() {
            Some(first) => format!("Akoe: nothing needs you: {}", diagnosis(first)),
            None => "Akoe: nothing listed".to_owned(),
        },
    }
}

/// One item's diagnosis, naming only its account, numbers, intervals and
/// dates.
pub fn diagnosis(item: &AttentionItem) -> String {
    let account = &item.account;
    match &item.what {
        AttentionWhat::Operation { operation, .. } => {
            format!("{account} operation {operation} may have reached the network")
        }
        AttentionWhat::Gap { interval, .. } => {
            format!("{account} messages {interval} cannot be recovered")
        }
        AttentionWhat::Pairing { trouble } => format!("{account} pairing: {trouble}"),
        AttentionWhat::Quota { bytes, .. } => {
            format!("{account} record quota {bytes} bytes reached")
        }
        AttentionWhat::Restored { copy } => format!("{account} restored from a copy of {copy}"),
        AttentionWhat::Unopened => format!("{account} store did not open"),
        AttentionWhat::Receipt { interval, .. } => {
            format!("{account} messages {interval} acknowledged as lost")
        }
    }
}

#[cfg(test)]
mod tests;
