//! A source's declared scope, as an adapter reads by it, and each room's
//! attention mode (§FS-record.7, §FS-record.7.1).
//!
//! No filter applies that nobody chose: a room with no chosen mode is read as
//! `all`, and a start date, once confirmed, never moves. `akoe-config` builds a
//! [`Scope`] from the configuration files; the reader is handed it by the
//! account's actor (§AR-networks.2).

use serde::{Deserialize, Serialize};

use crate::ids::{PersonId, StreamId};
use crate::name::ScopeName;
use crate::room::Room;
use crate::time::CalendarDate;

/// What Akoe reports from a room (§FS-record.7.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttentionMode {
    /// Its native threads, and its stream cut into episodes.
    #[default]
    All,
    /// Its stream as exchanges, and the native threads that address the owner
    /// or that the owner wrote in.
    Addressed,
    /// Nothing from the room.
    None,
}

/// The version of a declared scope: a mail thread stays selected while the
/// scope it was selected under stands (§AR-store.2, §FS-record.7.2).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct ScopeVersion(pub u32);

/// A declared scope of one account (§FS-record.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    /// The scope's name, `all` for an account that is not split.
    pub name: ScopeName,
    /// The version the person last confirmed.
    pub version: ScopeVersion,
    /// The fixed calendar date it starts at, if the person chose one.
    pub start_date: Option<CalendarDate>,
    /// The owner's identities on this network (§FS-names.4.2), for a reader
    /// whose selection reads them, as the mail filter does (§AR-networks.4).
    pub owner: Vec<PersonId>,
    /// What the network's choices were.
    pub network: NetworkScope,
}

/// The choices of a scope that depend on the network (§FS-record.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NetworkScope {
    /// A mail account's folders and selection.
    Mail(MailScope),
    /// A chat account's conversations and rooms.
    Chat(ChatScope),
}

/// A mail scope (§FS-record.7, §FS-record.7.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailScope {
    /// The incoming folders read, such as `INBOX`.
    pub folders: Vec<String>,
    /// The Sent folder, read for the owner's own messages (§FS-record.6.1).
    pub sent: Option<String>,
    /// The archive folder settle moves threads into; read like the others, and
    /// without one the account refuses settle (§FS-interfaces.3.3).
    pub archive: Option<String>,
    /// The filtered scope offered first, or all delivered mail.
    pub selection: MailSelection,
    /// Senders excluded by address, lower case (§FS-record.7.1).
    pub excluded_senders: Vec<String>,
    /// For an account split by label, which label rooms the scope holds
    /// (§FS-names.6, §FS-names.3.3).
    pub labels: LabelSelection,
}

/// The two mail scopes the activation offers, the filtered one first
/// (§FS-record.7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MailSelection {
    /// From the start date: mail from people the owner has written to, plus
    /// mail To or Cc the owner that carries no list or bulk header.
    Filtered,
    /// All delivered mail, from the beginning.
    AllDelivered,
}

impl MailSelection {
    /// The choice in the words the activation and `akoe config show` use.
    pub fn describe(self, start: Option<CalendarDate>) -> String {
        match (self, start) {
            (MailSelection::AllDelivered, None) => {
                "all delivered mail, from the beginning".to_owned()
            }
            (MailSelection::AllDelivered, Some(d)) => format!("all delivered mail, from {d}"),
            (MailSelection::Filtered, d) => format!(
                "from {}: mail from people you have written to, plus mail to you that is not \
                 list or bulk mail",
                d.map_or_else(|| "the start date".to_owned(), |d| d.to_string())
            ),
        }
    }
}

/// Which label rooms a mail scope holds (§FS-record.7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "labels", rename_all = "kebab-case")]
pub enum LabelSelection {
    /// Every thread, whatever its room: an account that is not split by label.
    #[default]
    Any,
    /// The threads in these label rooms.
    Rooms(Vec<String>),
    /// The threads in no label room.
    NoRoom,
}

/// A chat scope (§FS-record.7, §FS-record.7.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatScope {
    /// Which conversations it holds.
    pub selection: ChatSelection,
    /// Each room's chosen mode; a room not listed is read as `all`.
    pub rooms: Vec<RoomMode>,
    /// Direct conversations excluded by name.
    pub excluded: Vec<StreamId>,
    /// How far back each read looks again for edits, in days, on a network
    /// that finds them by re-reading (§FS-record.6.3).
    pub edit_window_days: Option<u32>,
}

/// Which conversations of a chat account a scope holds (§FS-record.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ChatSelection {
    /// Direct conversations only.
    Direct,
    /// Rooms only.
    Rooms,
    /// Both.
    Both,
    /// A named list of either.
    Named {
        /// Direct chats, by stream id.
        direct: Vec<StreamId>,
        /// Rooms, by their spelling.
        rooms: Vec<Room>,
    },
}

/// A room and the mode the person chose for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomMode {
    /// The room.
    pub room: Room,
    /// Its mode.
    pub mode: AttentionMode,
}

impl ChatScope {
    /// The mode `room` is read in: the one chosen, or `all` (§FS-record.7.1).
    pub fn mode_of(&self, room: &Room) -> AttentionMode {
        self.rooms
            .iter()
            .find(|r| &r.room == room)
            .map_or(AttentionMode::All, |r| r.mode)
    }

    /// Whether every room it admits is read with `all`, the only scope that may
    /// report a native thread whose parent room is unknown (§AR-networks.7).
    pub fn reads_every_room_with_all(&self) -> bool {
        self.rooms
            .iter()
            .all(|r| r.mode != AttentionMode::Addressed)
    }
}

impl Scope {
    /// The archive folder settle moves threads into, if the scope reads one.
    pub fn archive_folder(&self) -> Option<&str> {
        match &self.network {
            NetworkScope::Mail(m) => m.archive.as_deref(),
            NetworkScope::Chat(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(rooms: Vec<RoomMode>) -> ChatScope {
        ChatScope {
            selection: ChatSelection::Both,
            rooms,
            excluded: vec!["15550123@s.whatsapp.net".parse().unwrap()],
            edit_window_days: None,
        }
    }

    #[test]
    fn a_room_nobody_chose_for_is_read_as_all() {
        // §FS-record.7.1's example: the family group at all, two groups at addressed.
        let family = Room::WhatsApp {
            group: "F@g.us".into(),
        };
        let busy = Room::WhatsApp {
            group: "B@g.us".into(),
        };
        let s = chat(vec![
            RoomMode {
                room: family.clone(),
                mode: AttentionMode::All,
            },
            RoomMode {
                room: busy.clone(),
                mode: AttentionMode::Addressed,
            },
        ]);
        assert_eq!(s.mode_of(&busy), AttentionMode::Addressed);
        assert_eq!(s.mode_of(&family), AttentionMode::All);
        assert_eq!(
            s.mode_of(&Room::WhatsApp {
                group: "N@g.us".into()
            }),
            AttentionMode::All
        );
        assert!(!s.reads_every_room_with_all());
        assert!(chat(vec![]).reads_every_room_with_all());
        assert_eq!(AttentionMode::default(), AttentionMode::All);
    }

    #[test]
    fn the_mail_choices_say_what_they_are() {
        // §FS-record.7.2's example offer on 2026-12-05.
        let d = "2026-11-05".parse().unwrap();
        assert_eq!(
            MailSelection::Filtered.describe(Some(d)),
            "from 2026-11-05: mail from people you have written to, plus mail to you that is \
             not list or bulk mail"
        );
        assert_eq!(
            MailSelection::AllDelivered.describe(None),
            "all delivered mail, from the beginning"
        );
    }

    #[test]
    fn a_scope_without_an_archive_folder_cannot_settle() {
        let mut m = MailScope {
            folders: vec!["INBOX".into()],
            sent: Some("Sent".into()),
            archive: None,
            selection: MailSelection::AllDelivered,
            excluded_senders: vec![],
            labels: LabelSelection::Any,
        };
        let mut s = Scope {
            name: ScopeName::all(),
            version: ScopeVersion(1),
            start_date: None,
            owner: vec!["owner@example.org".parse().unwrap()],
            network: NetworkScope::Mail(m.clone()),
        };
        assert_eq!(s.archive_folder(), None);
        m.archive = Some("Archive".into());
        s.network = NetworkScope::Mail(m);
        assert_eq!(s.archive_folder(), Some("Archive"));
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Scope>(&json).unwrap(), s);
    }
}
