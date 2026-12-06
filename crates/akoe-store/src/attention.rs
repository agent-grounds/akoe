//! The `gap` and `trouble` tables, and what `attention` lists from the record
//! (§AR-store.2, §AR-rpc.2.4).
//!
//! An acknowledged gap is never deleted: it is the account's permanent
//! exception to coverage. Acknowledging changes no lease; the receipt period
//! bounds only how long `attention` mentions it. A trouble is a pairing or
//! quota trouble, with when it was found and when it cleared. When an item last
//! joined or left the list is worked out from those times.

use std::time::Duration;

use akoe_model::{GapId, Interval, Timestamp};
use rusqlite::{OptionalExtension, Row, params};

use crate::account::RestoreRecord;
use crate::codec::{T, i, ot, u, u32_of};
use crate::error::{Missing, Result, StoreError};
use crate::operation::OperationRecord;
use crate::store::Tx;

/// An unrecoverable interval (§FS-record.3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GapRecord {
    /// Its id, which `akoe ack-gap` names.
    pub id: GapId,
    /// The interval.
    pub interval: Interval,
    /// When Akoe found it.
    pub found_at: Timestamp,
    /// Who acknowledged it and when.
    pub acknowledged: Option<(u32, Timestamp)>,
    /// Until when `attention` lists its receipt, if the person chose a period.
    pub receipt_until: Option<Timestamp>,
}

/// A kind of pairing or quota trouble (§AR-store.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TroubleKind {
    /// A session or grant lost.
    SessionLost,
    /// A session or grant the network says will expire within the warning
    /// period.
    Expiring,
    /// The record past its quota's warning level.
    QuotaWarning,
    /// The record quota full.
    QuotaFull,
}

impl TroubleKind {
    fn word(self) -> &'static str {
        match self {
            TroubleKind::SessionLost => "session-lost",
            TroubleKind::Expiring => "expiring",
            TroubleKind::QuotaWarning => "quota-warning",
            TroubleKind::QuotaFull => "quota-full",
        }
    }

    fn from_word(w: &str) -> Option<Self> {
        [
            TroubleKind::SessionLost,
            TroubleKind::Expiring,
            TroubleKind::QuotaWarning,
            TroubleKind::QuotaFull,
        ]
        .into_iter()
        .find(|k| k.word() == w)
    }
}

/// A trouble as recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TroubleRecord {
    /// Its kind.
    pub kind: TroubleKind,
    /// When Akoe first found it.
    pub found_at: Timestamp,
    /// When it cleared; none while it lasts.
    pub cleared_at: Option<Timestamp>,
}

/// What `attention` lists for one account, from its record (§AR-rpc.2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttentionRecord {
    /// Every `unknown` operation with no finding.
    pub operations: Vec<OperationRecord>,
    /// Every gap no person has acknowledged.
    pub gaps: Vec<GapRecord>,
    /// Every trouble that has not cleared.
    pub troubles: Vec<TroubleRecord>,
    /// A restore no person has released.
    pub restore: Option<RestoreRecord>,
    /// Every acknowledged gap whose receipt period has not ended.
    pub receipts: Vec<GapRecord>,
    /// When an item last joined or left the list, up to now.
    pub changed_at: Option<Timestamp>,
}

const GAP_COLUMNS: &str = "id, from_at, to_at, found_at, acked_by, acked_at, receipt_until";

fn gap(r: &Row<'_>) -> rusqlite::Result<GapRecord> {
    let by: Option<i64> = r.get(4)?;
    let at: Option<T> = r.get(5)?;
    Ok(GapRecord {
        id: GapId(u(r.get(0)?)),
        interval: Interval {
            from: r.get::<_, T>(1)?.0,
            to: r.get::<_, T>(2)?.0,
        },
        found_at: r.get::<_, T>(3)?.0,
        acknowledged: by.zip(at).map(|(b, t)| (u32_of(b), t.0)),
        receipt_until: r.get::<_, Option<T>>(6)?.map(|t| t.0),
    })
}

impl Tx<'_> {
    /// Records a gap the keeper revealed (§FS-record.3.4).
    pub fn add_gap(&self, interval: Interval, found_at: Timestamp) -> Result<GapId> {
        self.conn().execute(
            "INSERT INTO gap (from_at, to_at, found_at) VALUES (?1, ?2, ?3)",
            params![T(interval.from), T(interval.to), T(found_at)],
        )?;
        Ok(GapId(u(self.conn().last_insert_rowid())))
    }

    /// Records a person's acknowledgement of a gap, and the period its
    /// receipt is listed for, if they chose one; a period that would end past
    /// any time is refused, and nothing is recorded (§FS-record.3.4).
    pub fn ack_gap(
        &self,
        id: GapId,
        by_uid: u32,
        at: Timestamp,
        receipt_days: Option<u32>,
    ) -> Result<()> {
        let until = match receipt_days {
            None => None,
            Some(d) => Some(
                at.checked_plus(Duration::from_secs(u64::from(d) * 86_400))
                    .ok_or(StoreError::Conflict("the receipt would end past any time"))?,
            ),
        };
        let n = self.conn().execute(
            "UPDATE gap SET acked_by = ?1, acked_at = ?2, receipt_until = ?3
             WHERE id = ?4 AND acked_at IS NULL",
            params![by_uid, T(at), ot(until), i(id.0)],
        )?;
        if n == 0 {
            self.gap(id)?.ok_or(StoreError::NotFound(Missing::Gap))?;
            return Err(StoreError::Conflict("the gap is already acknowledged"));
        }
        Ok(())
    }

    /// The gap `id`.
    pub fn gap(&self, id: GapId) -> Result<Option<GapRecord>> {
        let sql = format!("SELECT {GAP_COLUMNS} FROM gap WHERE id = ?1");
        Ok(self.conn().query_row(&sql, [i(id.0)], gap).optional()?)
    }

    /// Every gap, by id; the acknowledged ones are listed for good by
    /// `config show` (§AR-store.2).
    pub fn gaps(&self) -> Result<Vec<GapRecord>> {
        let sql = format!("SELECT {GAP_COLUMNS} FROM gap ORDER BY id");
        let mut st = self.conn().prepare_cached(&sql)?;
        let gaps = st
            .query_map([], gap)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(gaps)
    }

    /// Records that a trouble began; true when it was not already open.
    pub fn raise_trouble(&self, kind: TroubleKind, at: Timestamp) -> Result<bool> {
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO trouble (kind, found_at) VALUES (?1, ?2)",
            params![kind.word(), T(at)],
        )?;
        Ok(n == 1)
    }

    /// Records that an open trouble cleared; true when one was open.
    pub fn clear_trouble(&self, kind: TroubleKind, at: Timestamp) -> Result<bool> {
        let n = self.conn().execute(
            "UPDATE trouble SET cleared_at = ?1 WHERE kind = ?2 AND cleared_at IS NULL",
            params![T(at), kind.word()],
        )?;
        Ok(n == 1)
    }

    /// Every trouble, open and cleared, oldest first.
    pub fn troubles(&self) -> Result<Vec<TroubleRecord>> {
        let mut st = self
            .conn()
            .prepare_cached("SELECT kind, found_at, cleared_at FROM trouble ORDER BY id")?;
        let rows = st
            .query_map([], |r| {
                let kind: String = r.get(0)?;
                Ok((
                    kind,
                    r.get::<_, T>(1)?.0,
                    r.get::<_, Option<T>>(2)?.map(|t| t.0),
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(kind, found_at, cleared_at)| {
                Ok(TroubleRecord {
                    kind: TroubleKind::from_word(&kind)
                        .ok_or(StoreError::Corrupt("trouble.kind"))?,
                    found_at,
                    cleared_at,
                })
            })
            .collect()
    }

    /// What `attention` lists for this account at `now` (§AR-rpc.2.4).
    pub fn attention(&self, now: Timestamp) -> Result<AttentionRecord> {
        let operations = self.unresolved_operations()?;
        let all_gaps = self.gaps()?;
        let troubles = self.troubles()?;
        let account = self.account()?;
        let mut times: Vec<Timestamp> = Vec::new();
        for op in self.operations_where("state = 'unknown'", [])? {
            times.extend(op.outcome_at);
            times.extend(op.finding.map(|f| f.at));
        }
        for g in &all_gaps {
            times.push(g.found_at);
            times.extend(g.acknowledged.map(|(_, t)| t));
            times.extend(g.receipt_until);
        }
        for t in &troubles {
            times.push(t.found_at);
            times.extend(t.cleared_at);
        }
        if let Some(r) = account.restore {
            times.push(r.restored_at);
            times.extend(r.released_at);
        }
        let changed_at = times.into_iter().filter(|t| *t <= now).max();
        let (gaps, acked): (Vec<_>, Vec<_>) =
            all_gaps.into_iter().partition(|g| g.acknowledged.is_none());
        Ok(AttentionRecord {
            operations,
            gaps,
            troubles: troubles
                .into_iter()
                .filter(|t| t.cleared_at.is_none())
                .collect(),
            restore: account.restore.filter(RestoreRecord::holds),
            receipts: acked
                .into_iter()
                .filter(|g| g.receipt_until.is_some_and(|u| u > now))
                .collect(),
            changed_at,
        })
    }
}
