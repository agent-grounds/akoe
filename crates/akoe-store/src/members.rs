//! The messages a unit or a conversation holds, as the read methods answer
//! them, and what moved since a cursor (§AR-store.2.1, §AR-rpc.2).
//!
//! A thread's unit reports the members of every thread of its merge set
//! (§AR-store.2). A message's words are its newest revision's where the store
//! keeps words, in the record or the chat cache (§AR-store.4), and none once
//! it is deleted: a deleted message never shows its words (§FS-record.6.2).
//! Members come in the order a unit reports them: by server receipt and
//! native id for mail, in the order observed for a chat (§AR-forge.2).

use std::collections::BTreeMap;

use akoe_model::message::{Attachments, TaskState};
use akoe_model::scope::ScopeVersion;
use akoe_model::{
    ConversationKey, Generation, NativeId, OperationNumber, PersonId, ProjectName, Room, Timestamp,
};
use rusqlite::Row;

use crate::codec::{J, S, T, W, i, u, u32_of};
use crate::error::Result;
use crate::observed::ObservedId;
use crate::store::Tx;
use crate::unit::{UnitId, in_list};

/// A recorded message, with its newest words where they are stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRecord {
    /// Its row.
    pub id: ObservedId,
    /// The observation sequence it was first recorded at.
    pub seq: u64,
    /// Its conversation.
    pub conversation: ConversationKey,
    /// The unit that holds it, if any.
    pub unit: Option<UnitId>,
    /// Its native id.
    pub native_id: NativeId,
    /// Its author, in the form first reported (§FS-names.4.4).
    pub author: PersonId,
    /// The author's display name.
    pub author_name: Option<String>,
    /// Whether one of the owner's identities wrote it.
    pub mine: bool,
    /// Whether it natively addresses the owner.
    pub addresses_owner: bool,
    /// Its native task's state.
    pub task: Option<TaskState>,
    /// When it was first sent, at the network's full precision.
    pub sent_at: Timestamp,
    /// When its server received it, for mail.
    pub received_at: Option<Timestamp>,
    /// The generation it advanced to; none for Akoe's own read back.
    pub generation: Option<Generation>,
    /// Its newest words, where the store keeps them; none once deleted.
    pub words: Option<String>,
    /// Its revision number, from 1.
    pub revision: u32,
    /// When its newest revision was made.
    pub revised_at: Option<Timestamp>,
    /// Its deletion, if it was deleted.
    pub tombstone: Option<TombstoneRecord>,
    /// Its files, where stored; unknown otherwise.
    pub attachments: Attachments,
    /// The reactions on it now.
    pub reactions: Vec<ReactionRecord>,
    /// The operation it is Akoe's message of, if any.
    pub operation: Option<OperationNumber>,
    /// That operation's `--as` project.
    pub project: Option<ProjectName>,
}

impl MemberRecord {
    /// Where a mail member stands in its thread: Akoe's own by the `Date` it
    /// was rendered with, which a late filing of its Sent copy does not move,
    /// every other by when its server received it; ties by native id
    /// (§AR-forge.2.1).
    pub fn mail_place(&self) -> (Timestamp, &str) {
        let at = match self.operation {
            Some(_) => self.sent_at,
            None => self.received_at.unwrap_or(self.sent_at),
        };
        (at, self.native_id.as_str())
    }
}

/// A deletion as recorded (§FS-record.6.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TombstoneRecord {
    /// When it was deleted.
    pub at: Timestamp,
    /// The network's own deletion text, where it gave one.
    pub deletion_text: Option<String>,
}

/// A reaction on a message now (§AR-store.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionRecord {
    /// The emoji.
    pub emoji: String,
    /// Who reacted.
    pub person: PersonId,
    /// Whether that is one of the owner's identities.
    pub mine: bool,
    /// When it was added.
    pub added_at: Timestamp,
}

/// What moved after a cursor (§FS-interfaces.4.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The units whose members, or whose members' revisions, deletions or
    /// reactions, changed.
    pub units: Vec<UnitId>,
    /// Whether a message from someone other than the owner was first
    /// observed after it.
    pub inbound: bool,
}

/// A mail thread the record marks selected (§AR-networks.4 step 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedRecord {
    /// Its conversation.
    pub conversation: ConversationKey,
    /// Every native id the record holds for its merge set: its aliases and
    /// its observed messages.
    pub message_ids: Vec<NativeId>,
    /// Whether its unit is retired now.
    pub retired: bool,
}

/// A mail thread the record places in a label room (§AR-networks.4 step 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelledRecord {
    /// Its conversation, the canonical one of its merge set.
    pub conversation: ConversationKey,
    /// The label of its room.
    pub label: String,
    /// Every native id the record holds for its merge set.
    pub message_ids: Vec<NativeId>,
}

const COLUMNS: &str = "o.id, o.seq, o.conversation, o.unit, o.native_id, o.author,
    o.author_name, o.mine, o.addresses_owner, o.task, o.sent_at, o.received_at, o.generation,
    o.words, o.attachments, c.words, c.attachments,
    (SELECT MAX(number) FROM revision r WHERE r.observed = o.id),
    (SELECT words FROM revision r WHERE r.observed = o.id ORDER BY number DESC LIMIT 1),
    (SELECT at FROM revision r WHERE r.observed = o.id ORDER BY number DESC LIMIT 1),
    t.observed IS NOT NULL, t.at, t.deletion_text, o.operation, op.project";

const ORDER: &str = "COALESCE(o.received_at, o.sent_at),
    CASE WHEN o.received_at IS NULL THEN o.seq END, o.native_id";

fn member(r: &Row<'_>) -> rusqlite::Result<MemberRecord> {
    let revision: Option<i64> = r.get(17)?;
    let deleted: bool = r.get(20)?;
    let words = if deleted {
        None
    } else if revision.is_some() {
        r.get::<_, Option<String>>(18)?.or(r.get(15)?)
    } else {
        r.get::<_, Option<String>>(13)?.or(r.get(15)?)
    };
    let attachments = r
        .get::<_, Option<J<Attachments>>>(14)?
        .or(r.get::<_, Option<J<Attachments>>>(16)?)
        .map(|j| j.0)
        .unwrap_or_default();
    Ok(MemberRecord {
        id: ObservedId(u(r.get(0)?)),
        seq: u(r.get(1)?),
        conversation: ConversationKey(u(r.get(2)?)),
        unit: r.get::<_, Option<i64>>(3)?.map(|n| UnitId(u(n))),
        native_id: r.get::<_, S<NativeId>>(4)?.0,
        author: r.get::<_, S<PersonId>>(5)?.0,
        author_name: r.get(6)?,
        mine: r.get(7)?,
        addresses_owner: r.get(8)?,
        task: r.get::<_, Option<W<TaskState>>>(9)?.map(|w| w.0),
        sent_at: r.get::<_, T>(10)?.0,
        received_at: r.get::<_, Option<T>>(11)?.map(|t| t.0),
        generation: r.get::<_, Option<i64>>(12)?.map(|g| Generation(u(g))),
        words,
        revision: revision.map_or(1, u32_of),
        revised_at: r.get::<_, Option<T>>(19)?.map(|t| t.0),
        tombstone: if deleted {
            Some(TombstoneRecord {
                at: r.get::<_, T>(21)?.0,
                deletion_text: r.get(22)?,
            })
        } else {
            None
        },
        attachments,
        reactions: Vec::new(),
        operation: r.get::<_, Option<i64>>(23)?.map(|n| OperationNumber(u(n))),
        project: r.get::<_, Option<S<ProjectName>>>(24)?.map(|s| s.0),
    })
}

impl Tx<'_> {
    /// The members a unit reports, in order (§AR-store.2.1).
    pub fn members(&self, unit: UnitId) -> Result<Vec<MemberRecord>> {
        let group = self.unit_group(unit)?;
        self.members_where(&format!("o.unit IN {}", in_list(&group)))
    }

    /// Every message of `key`'s merge set, members of no unit included, in
    /// order: what the cutter is handed, and what `thread` shows of a stream
    /// (§AR-crates.1, §AR-rpc.2.1).
    pub fn messages_of(&self, key: ConversationKey) -> Result<Vec<MemberRecord>> {
        self.members_where(&format!("o.conversation IN {}", self.set_list(key)?))
    }

    fn members_where(&self, clause: &str) -> Result<Vec<MemberRecord>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM observed o
             LEFT JOIN chat_cache c ON c.observed = o.id
             LEFT JOIN tombstone t ON t.observed = o.id
             LEFT JOIN operation op ON op.number = o.operation
             WHERE {clause} ORDER BY {ORDER}"
        );
        let mut members = {
            let mut st = self.conn().prepare_cached(&sql)?;
            st.query_map([], member)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if members.is_empty() {
            return Ok(members);
        }
        let ids: Vec<String> = members.iter().map(|m| m.id.0.to_string()).collect();
        let sql = format!(
            "SELECT observed, emoji, person, mine, added_at FROM reaction
             WHERE removed_at IS NULL AND observed IN ({}) ORDER BY added_at, person, emoji",
            ids.join(",")
        );
        let mut by_message: BTreeMap<u64, Vec<ReactionRecord>> = BTreeMap::new();
        let mut st = self.conn().prepare(&sql)?;
        let rows = st.query_map([], |r| {
            Ok((
                u(r.get(0)?),
                ReactionRecord {
                    emoji: r.get(1)?,
                    person: r.get::<_, S<PersonId>>(2)?.0,
                    mine: r.get(3)?,
                    added_at: r.get::<_, T>(4)?.0,
                },
            ))
        })?;
        for row in rows {
            let (id, reaction) = row?;
            by_message.entry(id).or_default().push(reaction);
        }
        for m in &mut members {
            m.reactions = by_message.remove(&m.id.0).unwrap_or_default();
        }
        Ok(members)
    }

    /// What moved after the observation sequence `after` (§AR-rpc.2): the
    /// units the facts stamped after it touched (§AR-store.2.2). A message,
    /// revision, tombstone or reaction touches its message's unit; a merge the
    /// thread units of both its conversations; an operation, admitted, given
    /// an outcome or advancing its conversation, the unit its message joined,
    /// or else its thread's unit, so an accepted mail no read has shown yet
    /// moves its thread. Each unit brings the units its row reports with it.
    pub fn moved_since(&self, after: u64) -> Result<Moved> {
        let mut st = self.conn().prepare_cached(
            "SELECT unit FROM observed WHERE seq > ?1 AND unit IS NOT NULL
             UNION SELECT o.unit FROM revision r JOIN observed o ON o.id = r.observed
                   WHERE r.seq > ?1 AND o.unit IS NOT NULL
             UNION SELECT o.unit FROM tombstone t JOIN observed o ON o.id = t.observed
                   WHERE t.seq > ?1 AND o.unit IS NOT NULL
             UNION SELECT o.unit FROM reaction x JOIN observed o ON o.id = x.observed
                   WHERE x.seq > ?1 AND o.unit IS NOT NULL
             UNION SELECT g.id FROM merge m
                   JOIN unit g ON g.conversation IN (m.a, m.b) AND g.kind = 'thread'
                   WHERE m.seq > ?1
             UNION SELECT COALESCE(op.unit, g.id) FROM operation op
                   LEFT JOIN unit g ON g.conversation = op.conversation AND g.kind = 'thread'
                   WHERE (op.seq > ?1 OR op.outcome_seq > ?1 OR op.advanced_seq > ?1)
                     AND COALESCE(op.unit, g.id) IS NOT NULL",
        )?;
        let changed = st
            .query_map([i(after)], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut units = std::collections::BTreeSet::new();
        for unit in changed {
            units.extend(self.unit_group(UnitId(u(unit)))?);
        }
        let inbound: bool = self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM observed WHERE seq > ?1 AND NOT mine
                            AND generation IS NOT NULL)",
            [i(after)],
            |r| r.get(0),
        )?;
        Ok(Moved {
            units: units.into_iter().collect(),
            inbound,
        })
    }

    /// The mail threads the record marks selected under `version`
    /// (§AR-store.2, §FS-record.7.2).
    pub fn selected_threads(&self, version: ScopeVersion) -> Result<Vec<SelectedRecord>> {
        let keys = {
            let mut st = self.conn().prepare_cached(
                "SELECT key FROM conversation WHERE selected_version = ?1 ORDER BY key",
            )?;
            st.query_map([i64::from(version.0)], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut out = Vec::new();
        for key in keys {
            let key = ConversationKey(u(key));
            let message_ids = self.thread_ids(key)?;
            let retired = match self.newest_unit(key)? {
                Some(unit) => self.unit_known(unit)?.retired,
                None => false,
            };
            out.push(SelectedRecord {
                conversation: key,
                message_ids,
                retired,
            });
        }
        Ok(out)
    }

    /// The mail threads the record places in a label room, whichever scope
    /// selected them (§AR-networks.4 step 4, §AR-store.2.2).
    pub fn labelled_threads(&self) -> Result<Vec<LabelledRecord>> {
        let rooms = {
            let mut st = self.conn().prepare_cached(
                "SELECT key, room FROM conversation
                 WHERE shape = 'thread' AND native IS NULL AND key = canonical
                   AND room IS NOT NULL ORDER BY key",
            )?;
            st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, S<Room>>(1)?.0)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut out = Vec::new();
        for (key, room) in rooms {
            let Room::Mail { label, .. } = room else {
                continue;
            };
            let key = ConversationKey(u(key));
            out.push(LabelledRecord {
                conversation: key,
                label,
                message_ids: self.thread_ids(key)?,
            });
        }
        Ok(out)
    }

    /// Every native id the record holds for `key`'s merge set: its aliases
    /// and its observed messages.
    fn thread_ids(&self, key: ConversationKey) -> Result<Vec<NativeId>> {
        let set = self.set_list(key)?;
        let sql = format!(
            "SELECT native FROM alias WHERE conversation IN {set}
             UNION SELECT native_id FROM observed WHERE conversation IN {set} ORDER BY 1"
        );
        let mut st = self.conn().prepare(&sql)?;
        st.query_map([], |r| Ok(r.get::<_, S<NativeId>>(0)?.0))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }
}
