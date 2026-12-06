//! The chat choices of a scope and each room's attention mode (§FS-record.7,
//! §FS-record.7.1).
//!
//! A chat scope holds direct conversations, rooms, both, or a named list of
//! either; it may exclude direct conversations by name, and a reader that finds
//! edits by reading again says how far back (§FS-record.6.3). Attention is
//! chosen per room, once for the account, in its `[attention]` table; a room
//! nobody chose for is read as `all`. Nothing here builds an adapter: these
//! choices serve every chat network the same way.

use akoe_model::scope::{ChatScope, ChatSelection, RoomMode};
use akoe_model::{AttentionMode, Network, Room, StreamId};

use crate::tree::{Doc, Item, Table};

/// Reads a room's spelling, which must be the account's network's
/// (§FS-names.3.1).
pub(crate) fn room(doc: &mut Doc<'_>, item: &Item<'_, '_>, network: Network) -> Option<Room> {
    let r: Room = item.parse(doc)?;
    if r.scheme() != network.as_str() {
        item.fail(
            doc,
            format!("a room of this account is spelled {}:…", network.as_str()),
        );
        return None;
    }
    Some(r)
}

/// Reads the account's `[attention]` table: each room's spelling and its mode.
pub(crate) fn attention(
    doc: &mut Doc<'_>,
    mut t: Table<'_, '_>,
    network: Network,
) -> Vec<RoomMode> {
    let mut out: Vec<RoomMode> = Vec::new();
    for e in t.entries("room") {
        let room = match e.key.parse::<Room>() {
            Ok(r) if r.scheme() == network.as_str() => Some(r),
            Ok(_) => {
                let why = format!("a room of this account is spelled {}:…", network.as_str());
                doc.fail(Some(e.key_span.clone()), &e.item.path, why);
                None
            }
            Err(err) => {
                let why = format!("not a valid room: {}", err.why);
                doc.fail(Some(e.key_span.clone()), &e.item.path, why);
                None
            }
        };
        let mode = match e.item.str(doc) {
            Some("all") => Some(AttentionMode::All),
            Some("addressed") => Some(AttentionMode::Addressed),
            Some("none") => Some(AttentionMode::None),
            Some(_) => {
                e.item.fail(doc, "expected all, addressed or none");
                None
            }
            None => None,
        };
        if let (Some(room), Some(mode)) = (room, mode) {
            out.push(RoomMode { room, mode });
        }
    }
    t.finish(doc);
    out.sort_by_key(|r| r.room.to_string());
    out
}

/// Reads a scope's chat choices; `rooms` is the account's attention.
pub(crate) fn scope(
    doc: &mut Doc<'_>,
    t: &mut Table<'_, '_>,
    network: Network,
    rooms: &[RoomMode],
) -> Option<ChatScope> {
    let word = t.require(doc, "selection").and_then(|i| {
        let w = i.str(doc)?;
        if ["direct", "rooms", "both", "named"].contains(&w) {
            Some((i, w))
        } else {
            i.fail(doc, "expected direct, rooms, both or named");
            None
        }
    });
    let direct = t.take("direct");
    let named_rooms = t.take("rooms");
    let excluded = t
        .take("excluded")
        .map(|i| i.parse_all::<StreamId>(doc).unwrap_or_default())
        .unwrap_or_default();
    // §FS-record.6.3: only Slack and Discord are read again for edits; Matrix's
    // sync delivers its edits and redactions, so it has no window.
    let window = t.take("edit_window_days").and_then(|i| {
        let rereads = matches!(network, Network::Slack | Network::Discord);
        if !rereads {
            i.fail(
                doc,
                "only a network read again for edits has an edit window",
            );
            return None;
        }
        i.u32(doc, 1)
    });
    let (item, word) = word?;
    let selection = match word {
        "named" => {
            let before = doc.problems.len();
            let direct = direct.map_or(Some(Vec::new()), |i| i.parse_all::<StreamId>(doc))?;
            let rooms = match named_rooms {
                None => Vec::new(),
                Some(i) => i
                    .array(doc)?
                    .iter()
                    .filter_map(|r| room(doc, r, network))
                    .collect(),
            };
            if doc.problems.len() > before {
                return None;
            }
            if direct.is_empty() && rooms.is_empty() {
                item.fail(doc, "a named scope names at least one direct chat or room");
                return None;
            }
            if direct.iter().any(|d| excluded.contains(d)) {
                item.fail(doc, "a direct chat is both named and excluded");
                return None;
            }
            ChatSelection::Named { direct, rooms }
        }
        other => {
            if direct.is_some() || named_rooms.is_some() {
                for i in direct.iter().chain(named_rooms.iter()) {
                    i.fail(doc, "only a named scope lists its direct chats and rooms");
                }
                return None;
            }
            match other {
                "direct" => ChatSelection::Direct,
                "rooms" => ChatSelection::Rooms,
                _ => ChatSelection::Both,
            }
        }
    };
    Some(ChatScope {
        selection,
        rooms: rooms.to_vec(),
        excluded,
        edit_window_days: window,
    })
}
