//! The `conversation` table: one row per native thread or stream, keyed by an
//! internal integer that never changes (§AR-store.2).
//!
//! A row holds its venue, its room spelled as first reported, when Akoe first
//! saw it, the generation (§AR-ledger.5) and, for a mail thread, when it was
//! first selected and under which scope version (§FS-record.7.2). A row's
//! reported id is derived from its key and the account's epoch for an issued
//! mail thread (§FS-names.1.2), and is the network's id otherwise.

use akoe_model::scope::ScopeVersion;
use akoe_model::{
    ConversationId, ConversationKey, Generation, IdentityEpoch, IssuedId, NativeId, Room, StreamId,
    Timestamp,
};
use rusqlite::{OptionalExtension, Row, params};

use crate::codec::{S, T, i, u};
use crate::error::{Missing, Result, StoreError};
use crate::store::Tx;
use crate::unit::UnitId;

/// What a conversation is at its network (§FS-names.1.1).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ConversationVenue {
    /// A generic mail thread, whose id Akoe issues (§FS-names.1.2).
    MailThread,
    /// A native thread, by the network's id.
    Thread(NativeId),
    /// A stream, by the network's id, reported as units (§AR-store.2.1).
    Stream(StreamId),
}

impl ConversationVenue {
    fn shape(&self) -> &'static str {
        match self {
            ConversationVenue::Stream(_) => "stream",
            _ => "thread",
        }
    }

    fn native(&self) -> Option<&str> {
        match self {
            ConversationVenue::MailThread => None,
            ConversationVenue::Thread(id) => Some(id.as_str()),
            ConversationVenue::Stream(id) => Some(id.as_str()),
        }
    }

    fn from_columns(shape: &str, native: Option<String>) -> Result<Self> {
        let bad = || StoreError::Corrupt("conversation.native");
        match (shape, native) {
            ("thread", None) => Ok(ConversationVenue::MailThread),
            ("thread", Some(n)) => n.parse().map(ConversationVenue::Thread).map_err(|_| bad()),
            ("stream", Some(n)) => n.parse().map(ConversationVenue::Stream).map_err(|_| bad()),
            _ => Err(bad()),
        }
    }
}

/// A conversation to create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewConversation {
    /// What it is.
    pub venue: ConversationVenue,
    /// Its room, spelled as the adapter first reported it; none for a direct
    /// conversation and for a mail thread until a label sets one.
    pub room: Option<Room>,
    /// A native thread whose parent room could not be established
    /// (§FS-names.3.1), listed as an unsupported mapping.
    pub parent_unknown: bool,
    /// When Akoe first saw it.
    pub first_seen: Timestamp,
}

/// A conversation just created: its key, and for a thread its one unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Created {
    /// The new key.
    pub key: ConversationKey,
    /// A thread's unit; a stream has none until its first unit opens.
    pub unit: Option<UnitId>,
}

/// A `conversation` row, with the generation of its merge set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationRecord {
    /// Its key.
    pub key: ConversationKey,
    /// The canonical conversation of its merge set: itself, or the lowest key
    /// a merge joined it to (§AR-store.2).
    pub canonical: ConversationKey,
    /// What it is.
    pub venue: ConversationVenue,
    /// Its room, as first spelled.
    pub room: Option<Room>,
    /// Whether its parent room could not be established.
    pub parent_unknown: bool,
    /// When Akoe first saw it.
    pub first_seen: Timestamp,
    /// The generation of its merge set (§AR-ledger.5).
    pub generation: Generation,
    /// When a mail thread was first selected, and the scope version it was
    /// selected under.
    pub selected: Option<(Timestamp, ScopeVersion)>,
    /// Its reported id in the current epoch.
    pub reported: ConversationId,
}

/// The reported id of a conversation (§FS-names.1, §AR-store.2).
pub(crate) fn reported_id(
    key: ConversationKey,
    venue: &ConversationVenue,
    epoch: IdentityEpoch,
) -> Result<ConversationId> {
    Ok(match venue {
        ConversationVenue::MailThread => IssuedId::new(key, epoch).into(),
        ConversationVenue::Thread(id) => id
            .as_str()
            .parse()
            .map_err(|_| StoreError::Corrupt("conversation.native"))?,
        ConversationVenue::Stream(id) => id.clone().into(),
    })
}

/// A row's room, read with its set's canonical row as `s`: a mail thread's is
/// its set's, on the canonical row; any other row's is its own
/// (§AR-store.2.2).
macro_rules! room {
    () => {
        "CASE WHEN c.native IS NULL THEN s.room ELSE c.room END"
    };
}

const ROOM: &str = room!();

const COLUMNS: &str = concat!(
    "c.key, c.canonical, c.shape, c.native, ",
    room!(),
    ", c.parent_unknown, c.first_seen, s.generation, c.selected_at, c.selected_version"
);

fn record(r: &Row<'_>, epoch: IdentityEpoch) -> Result<ConversationRecord> {
    let key = ConversationKey(u(r.get(0)?));
    let shape: String = r.get(2)?;
    let venue = ConversationVenue::from_columns(&shape, r.get(3)?)?;
    let selected_at: Option<T> = r.get(8)?;
    let version: Option<i64> = r.get(9)?;
    Ok(ConversationRecord {
        key,
        canonical: ConversationKey(u(r.get(1)?)),
        reported: reported_id(key, &venue, epoch)?,
        venue,
        room: r.get::<_, Option<S<Room>>>(4)?.map(|s| s.0),
        parent_unknown: r.get(5)?,
        first_seen: r.get::<_, T>(6)?.0,
        generation: Generation(u(r.get(7)?)),
        selected: selected_at
            .zip(version)
            .map(|(t, v)| (t.0, ScopeVersion(crate::codec::u32_of(v)))),
    })
}

impl Tx<'_> {
    /// Creates a conversation; a thread gets its one unit in the same
    /// transaction (§AR-store.2.1, §AR-ledger.2 step 8).
    pub fn create_conversation(&self, c: &NewConversation) -> Result<Created> {
        self.conn().execute(
            "INSERT INTO conversation (shape, native, room, parent_unknown, first_seen)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                c.venue.shape(),
                c.venue.native(),
                c.room.as_ref().map(S),
                c.parent_unknown,
                T(c.first_seen)
            ],
        )?;
        let key = ConversationKey(u(self.conn().last_insert_rowid()));
        self.conn().execute(
            "UPDATE conversation SET canonical = key WHERE key = ?1",
            [i(key.0)],
        )?;
        let unit = match c.venue {
            ConversationVenue::Stream(_) => None,
            _ => Some(self.insert_thread_unit(key, c.first_seen)?),
        };
        Ok(Created { key, unit })
    }

    /// The conversation `key`.
    pub fn conversation(&self, key: ConversationKey) -> Result<Option<ConversationRecord>> {
        let epoch = self.epoch()?;
        let sql = format!(
            "SELECT {COLUMNS} FROM conversation c JOIN conversation s ON s.key = c.canonical
             WHERE c.key = ?1"
        );
        let mut st = self.conn().prepare_cached(&sql)?;
        let mut rows = st.query([i(key.0)])?;
        rows.next()?.map(|r| record(r, epoch)).transpose()
    }

    /// The conversation `key`, which must exist.
    pub fn conversation_known(&self, key: ConversationKey) -> Result<ConversationRecord> {
        self.conversation(key)?
            .ok_or(StoreError::NotFound(Missing::Conversation))
    }

    /// Every conversation, by key.
    pub fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        let epoch = self.epoch()?;
        let sql = format!(
            "SELECT {COLUMNS} FROM conversation c JOIN conversation s ON s.key = c.canonical
             ORDER BY c.key"
        );
        let mut st = self.conn().prepare_cached(&sql)?;
        let mut rows = st.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(record(r, epoch)?);
        }
        Ok(out)
    }

    /// The conversation of a native thread or stream, by the network's id.
    pub fn find_venue(&self, venue: &ConversationVenue) -> Result<Option<ConversationKey>> {
        let Some(native) = venue.native() else {
            return Ok(None);
        };
        let key: Option<i64> = self
            .conn()
            .query_row(
                "SELECT key FROM conversation WHERE shape = ?1 AND native = ?2",
                params![venue.shape(), native],
                |r| r.get(0),
            )
            .optional()?;
        Ok(key.map(|k| ConversationKey(u(k))))
    }

    /// The canonical conversation of `key`'s merge set (§AR-store.2).
    pub fn canonical(&self, key: ConversationKey) -> Result<ConversationKey> {
        let c: Option<i64> = self
            .conn()
            .query_row(
                "SELECT canonical FROM conversation WHERE key = ?1",
                [i(key.0)],
                |r| r.get(0),
            )
            .optional()?;
        c.map(|c| ConversationKey(u(c)))
            .ok_or(StoreError::NotFound(Missing::Conversation))
    }

    /// Every conversation of `key`'s merge set, itself included, by key.
    pub fn set_members(&self, key: ConversationKey) -> Result<Vec<ConversationKey>> {
        let canonical = self.canonical(key)?;
        let mut st = self
            .conn()
            .prepare_cached("SELECT key FROM conversation WHERE canonical = ?1 ORDER BY key")?;
        let keys = st
            .query_map([i(canonical.0)], |r| r.get::<_, i64>(0))?
            .map(|k| k.map(|k| ConversationKey(u(k))))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(keys)
    }

    /// The generation of `key`'s merge set, kept on its canonical row
    /// (§AR-ledger.5).
    pub fn generation(&self, key: ConversationKey) -> Result<Generation> {
        let canonical = self.canonical(key)?;
        let g: i64 = self.conn().query_row(
            "SELECT generation FROM conversation WHERE key = ?1",
            [i(canonical.0)],
            |r| r.get(0),
        )?;
        Ok(Generation(u(g)))
    }

    /// Advances `key`'s set by one fact, in the fact's transaction, and
    /// returns the generation the fact records (§AR-ledger.5).
    pub(crate) fn advance(&self, key: ConversationKey) -> Result<Generation> {
        let canonical = self.canonical(key)?;
        let g: i64 = self.conn().query_row(
            "UPDATE conversation SET generation = generation + 1 WHERE key = ?1
             RETURNING generation",
            [i(canonical.0)],
            |r| r.get(0),
        )?;
        Ok(Generation(u(g)))
    }

    /// Sets a mail thread's room, on its set's canonical row, from its first
    /// operation with a label that was recorded `accepted` or found `sent`; a
    /// later one, or a room already set, changes nothing (§FS-names.3.3,
    /// §AR-store.2.2). True when it set the room.
    pub fn set_label_room(&self, key: ConversationKey, room: &Room) -> Result<bool> {
        let canonical = self.canonical(key)?;
        let n = self.conn().execute(
            "UPDATE conversation SET room = ?1 WHERE key = ?2 AND room IS NULL",
            params![S(room), i(canonical.0)],
        )?;
        Ok(n == 1)
    }

    /// Marks a mail thread selected under `version`, keeping when it was
    /// first selected (§FS-record.7.2, §AR-networks.4 step 4).
    pub fn mark_selected(
        &self,
        key: ConversationKey,
        version: ScopeVersion,
        at: Timestamp,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE conversation SET selected_version = ?1,
                    selected_at = COALESCE(selected_at, ?2)
             WHERE key = ?3",
            params![i64::from(version.0), T(at), i(key.0)],
        )?;
        Ok(())
    }

    /// Each room seen, from `conversation.room`, with the earliest time Akoe
    /// first saw one of its conversations (§AR-store.2.1); a mail thread's
    /// room is its set's (§AR-store.2.2).
    pub fn rooms_seen(&self) -> Result<Vec<(Room, Timestamp)>> {
        let sql = format!(
            "SELECT room, MIN(first_seen) FROM (
                 SELECT {ROOM} AS room, c.first_seen
                 FROM conversation c JOIN conversation s ON s.key = c.canonical)
             WHERE room IS NOT NULL GROUP BY room ORDER BY room"
        );
        let mut st = self.conn().prepare_cached(&sql)?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, S<Room>>(0)?.0, r.get::<_, T>(1)?.0)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The native threads whose parent room could not be established, which
    /// `config show` lists as unsupported mappings (§FS-names.3.1).
    pub fn unsupported_threads(&self) -> Result<Vec<ConversationKey>> {
        let mut st = self
            .conn()
            .prepare_cached("SELECT key FROM conversation WHERE parent_unknown ORDER BY key")?;
        let keys = st
            .query_map([], |r| r.get::<_, i64>(0))?
            .map(|k| k.map(|k| ConversationKey(u(k))))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(keys)
    }
}
