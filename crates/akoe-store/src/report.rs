//! Units as the read methods answer them, and a reported id resolved back to
//! its unit (§AR-store.2.1, §AR-rpc.2.1, §AR-rpc.2.2).
//!
//! A unit is reported unless it is retired, or no observed message belongs to
//! it yet (§AR-ledger.2 step 8). A retired unit is reported again once the
//! store records, after its retirement, an inbound message that joins it, or a
//! revision or tombstone of one of its inbound messages (§FS-record.4.1).
//! Which source answers a unit, and whether its room's mode admits it, is the
//! daemon's to work out from the configuration (§FS-names.6).

use akoe_model::scope::AttentionMode;
use akoe_model::unit::{Retirement, Seal, SealReason, UnitKind};
use akoe_model::{
    ConversationId, ConversationKey, Generation, IdentityEpoch, IssuedId, ScopeName, Timestamp,
    UnitKey, UnitOrdinal,
};
use rusqlite::Row;

use crate::codec::{S, T, W, i, u, u32_of};
use crate::conversation::ConversationVenue;
use crate::error::{Missing, Result, StoreError};
use crate::observed::ObservedId;
use crate::store::Tx;
use crate::unit::{UnitId, in_list};

/// A `unit` row with what is worked out from the record around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitRecord {
    /// Its key.
    pub id: UnitId,
    /// Its conversation: a native thread, or the whole stream.
    pub conversation: ConversationKey,
    /// Its ordinal: 1 for a thread.
    pub ordinal: UnitOrdinal,
    /// Thread, episode or exchange.
    pub kind: UnitKind,
    /// When it opened.
    pub opened_at: Timestamp,
    /// The scope a stream unit was reported under, for a split account.
    pub scope: Option<ScopeName>,
    /// The attention mode a stream unit's room was read in when it opened.
    pub mode: Option<AttentionMode>,
    /// Its stored title; none for a mail thread, whose title is read with it.
    pub title: Option<String>,
    /// The message its title was taken from.
    pub title_from: Option<ObservedId>,
    /// The time of its newest member, revision or tombstone.
    pub updated_at: Option<Timestamp>,
    /// When and why it sealed.
    pub seal: Option<Seal>,
    /// A person's retirement of it, if any.
    pub retirement: Option<Retirement>,
    /// Whether it is retired now: retired, and not brought back since.
    pub retired: bool,
    /// When a person purged its words.
    pub purged_at: Option<Timestamp>,
    /// Whether it is its conversation's newest unit, the one that carries a
    /// live descriptor (§AR-forge.4).
    pub newest: bool,
    /// How many observed messages it reports: for a thread, the members of
    /// every thread of its merge set (§AR-store.2).
    pub members: u32,
    /// The generation of its conversation's merge set.
    pub generation: Generation,
    /// Its reported id in the current epoch.
    pub reported: ConversationId,
}

/// A reported id resolved: the conversation, and the unit unless the id named
/// a whole stream (§AR-rpc.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved {
    /// The conversation.
    pub conversation: ConversationKey,
    /// The unit; none for a stream's own id.
    pub unit: Option<UnitId>,
}

const COLUMNS: &str = "u.id, u.conversation, u.ordinal, u.kind, u.opened_at, u.scope, u.mode,
    u.title, u.title_from, u.updated_at, u.sealed_at, u.seal_reason, u.retired_at,
    u.retired_by, u.retired_generation, u.retired_seq, u.purged_at,
    u.ordinal = (SELECT MAX(ordinal) FROM unit x WHERE x.conversation = u.conversation)";

/// The columns of one unit, before what the record around it says.
struct Raw {
    rec: UnitRecord,
    retired_seq: Option<i64>,
}

fn raw(r: &Row<'_>) -> rusqlite::Result<Raw> {
    let sealed: Option<T> = r.get(10)?;
    let reason: Option<W<SealReason>> = r.get(11)?;
    let retired_at: Option<T> = r.get(12)?;
    let rec = UnitRecord {
        id: UnitId(u(r.get(0)?)),
        conversation: ConversationKey(u(r.get(1)?)),
        ordinal: UnitOrdinal::new(u32_of(r.get(2)?)).unwrap_or(UnitOrdinal::FIRST),
        kind: r.get::<_, W<UnitKind>>(3)?.0,
        opened_at: r.get::<_, T>(4)?.0,
        scope: r.get::<_, Option<S<ScopeName>>>(5)?.map(|s| s.0),
        mode: r.get::<_, Option<W<AttentionMode>>>(6)?.map(|w| w.0),
        title: r.get(7)?,
        title_from: r.get::<_, Option<i64>>(8)?.map(|n| ObservedId(u(n))),
        updated_at: r.get::<_, Option<T>>(9)?.map(|t| t.0),
        seal: sealed.zip(reason).map(|(t, w)| Seal {
            at: t.0,
            reason: w.0,
        }),
        retirement: match retired_at {
            Some(t) => Some(Retirement {
                at: t.0,
                by_uid: u32_of(r.get::<_, Option<i64>>(13)?.unwrap_or(0)),
                generation: Generation(u(r.get::<_, Option<i64>>(14)?.unwrap_or(0))),
            }),
            None => None,
        },
        retired: false,
        purged_at: r.get::<_, Option<T>>(16)?.map(|t| t.0),
        newest: r.get(17)?,
        members: 0,
        generation: Generation::ZERO,
        // Set from the conversation's venue and the epoch once read.
        reported: IssuedId::new(ConversationKey(u(r.get(1)?)), IdentityEpoch::FIRST).into(),
    };
    Ok(Raw {
        rec,
        retired_seq: r.get(15)?,
    })
}

impl Tx<'_> {
    /// The unit `id`.
    pub fn unit(&self, id: UnitId) -> Result<Option<UnitRecord>> {
        let mut units = self.units_where("u.id = ?1", [i(id.0)])?;
        Ok(units.pop())
    }

    /// The unit `id`, which must exist.
    pub fn unit_known(&self, id: UnitId) -> Result<UnitRecord> {
        self.unit(id)?.ok_or(StoreError::NotFound(Missing::Unit))
    }

    /// Every unit of a conversation, by ordinal: a stream's closed and retired
    /// units included, as `thread` answers (§AR-rpc.2.1).
    pub fn units_of(&self, key: ConversationKey) -> Result<Vec<UnitRecord>> {
        self.units_where("u.conversation = ?1", [i(key.0)])
    }

    /// Every unit, by conversation and ordinal.
    pub fn units(&self) -> Result<Vec<UnitRecord>> {
        self.units_where("1", [])
    }

    /// The units a source may report: not retired, and holding at least one
    /// observed message (§AR-store.2.1, §AR-ledger.2 step 8).
    pub fn reported_units(&self) -> Result<Vec<UnitRecord>> {
        Ok(self
            .units()?
            .into_iter()
            .filter(|u| !u.retired && u.members > 0)
            .collect())
    }

    fn units_where(&self, clause: &str, args: impl rusqlite::Params) -> Result<Vec<UnitRecord>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM unit u WHERE {clause} ORDER BY u.conversation, u.ordinal"
        );
        let raws = {
            let mut st = self.conn().prepare_cached(&sql)?;
            st.query_map(args, raw)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let epoch = self.epoch()?;
        let mut out = Vec::with_capacity(raws.len());
        for Raw {
            mut rec,
            retired_seq,
        } in raws
        {
            let conv = self.conversation_known(rec.conversation)?;
            let base = crate::conversation::reported_id(conv.key, &conv.venue, epoch)?;
            rec.reported = match &conv.venue {
                ConversationVenue::Stream(s) => UnitKey::new(s.clone(), rec.ordinal).into(),
                _ => base,
            };
            rec.generation = conv.generation;
            let group = self.unit_group(rec.id)?;
            rec.members = self.count_members(&group)?;
            rec.retired = match retired_seq {
                Some(seq) => !self.brought_back(&group, seq)?,
                None => false,
            };
            out.push(rec);
        }
        Ok(out)
    }

    fn count_members(&self, group: &[UnitId]) -> Result<u32> {
        let sql = format!(
            "SELECT COUNT(*) FROM observed WHERE unit IN {}",
            in_list(group)
        );
        let n: i64 = self.conn().query_row(&sql, [], |r| r.get(0))?;
        Ok(u32_of(n))
    }

    /// Whether an inbound change joined `group` after the retirement at
    /// observation sequence `seq` (§AR-store.2.1, §FS-record.6.4).
    fn brought_back(&self, group: &[UnitId], seq: i64) -> Result<bool> {
        let list = in_list(group);
        let sql = format!(
            "SELECT EXISTS (SELECT 1 FROM observed o WHERE o.unit IN {list} AND NOT o.mine
                             AND o.generation IS NOT NULL AND o.seq > ?1)
                 OR EXISTS (SELECT 1 FROM revision r JOIN observed o ON o.id = r.observed
                            WHERE o.unit IN {list} AND NOT o.mine AND r.seq > ?1)
                 OR EXISTS (SELECT 1 FROM tombstone t JOIN observed o ON o.id = t.observed
                            WHERE o.unit IN {list} AND NOT o.mine AND t.seq > ?1)"
        );
        Ok(self.conn().query_row(&sql, [seq], |r| r.get(0))?)
    }

    /// Resolves a reported id to its conversation and unit: a unit key
    /// `<stream>~<n>`, an issued id of the current epoch, or a native thread's
    /// or a stream's own id (§AR-rpc.2.1, §FS-interfaces.4.2).
    pub fn resolve_reported(&self, id: &ConversationId) -> Result<Option<Resolved>> {
        if let Some(key) = id.as_unit() {
            let venue = ConversationVenue::Stream(key.stream().clone());
            if let Some(conv) = self.find_venue(&venue)? {
                let unit = self
                    .units_of(conv)?
                    .into_iter()
                    .find(|u| u.ordinal == key.ordinal());
                return Ok(unit.map(|u| Resolved {
                    conversation: conv,
                    unit: Some(u.id),
                }));
            }
        }
        if let Some(issued) = id.as_issued()
            && issued.epoch() == self.epoch()?
            && let Some(conv) = self.conversation(issued.key())?
            && conv.venue == ConversationVenue::MailThread
        {
            return Ok(Some(Resolved {
                conversation: conv.key,
                unit: self.newest_unit(conv.key)?,
            }));
        }
        if let Ok(native) = id.as_str().parse()
            && let Some(conv) = self.find_venue(&ConversationVenue::Thread(native))?
        {
            return Ok(Some(Resolved {
                conversation: conv,
                unit: self.newest_unit(conv)?,
            }));
        }
        if let Ok(stream) = id.as_str().parse()
            && let Some(conv) = self.find_venue(&ConversationVenue::Stream(stream))?
        {
            return Ok(Some(Resolved {
                conversation: conv,
                unit: None,
            }));
        }
        Ok(None)
    }
}
