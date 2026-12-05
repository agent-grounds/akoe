//! The `follow_up` table: each label or Sent filing an accepted operation
//! owes, and its state (§AR-store.3).
//!
//! A follow-up is repeated until it succeeds and never submits the message
//! again (§AR-ledger.3); recovery leaves a pending one pending
//! (§AR-ledger.4), and a purge refuses while one is pending on bytes it would
//! delete (§AR-store.5).

use akoe_model::{OperationNumber, OperationState, Timestamp};
use rusqlite::{Row, params};

use crate::codec::{T, i, u, u32_of};
use crate::error::{Missing, Result, StoreError};
use crate::store::Tx;

/// A follow-up's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FollowUpId(pub u64);

/// What a follow-up does at the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FollowUpKind {
    /// File the sent copy into a folder (§FS-sending.11).
    SentFiling,
    /// Apply a label, on a server that has labels (§FS-interfaces.5).
    Label,
}

impl FollowUpKind {
    fn word(self) -> &'static str {
        match self {
            FollowUpKind::SentFiling => "sent-filing",
            FollowUpKind::Label => "label",
        }
    }
}

/// A follow-up as recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUpRecord {
    /// Its key.
    pub id: FollowUpId,
    /// The accepted operation that owes it.
    pub operation: OperationNumber,
    /// What it does.
    pub kind: FollowUpKind,
    /// The folder or the label.
    pub target: String,
    /// When it was recorded.
    pub created_at: Timestamp,
    /// How many times it was tried.
    pub tries: u32,
    /// When it was last tried.
    pub tried_at: Option<Timestamp>,
    /// When it succeeded; none while pending.
    pub done_at: Option<Timestamp>,
}

const COLUMNS: &str = "id, operation, kind, target, created_at, tries, tried_at, done_at";

fn record(r: &Row<'_>) -> rusqlite::Result<FollowUpRecord> {
    let kind: String = r.get(2)?;
    Ok(FollowUpRecord {
        id: FollowUpId(u(r.get(0)?)),
        operation: OperationNumber(u(r.get(1)?)),
        kind: if kind == "label" {
            FollowUpKind::Label
        } else {
            FollowUpKind::SentFiling
        },
        target: r.get(3)?,
        created_at: r.get::<_, T>(4)?.0,
        tries: u32_of(r.get(5)?),
        tried_at: r.get::<_, Option<T>>(6)?.map(|t| t.0),
        done_at: r.get::<_, Option<T>>(7)?.map(|t| t.0),
    })
}

impl Tx<'_> {
    /// Records a follow-up an accepted operation owes, in its Record
    /// transaction. One of each kind per operation; a second is the first.
    pub fn add_follow_up(
        &self,
        operation: OperationNumber,
        kind: FollowUpKind,
        target: &str,
        at: Timestamp,
    ) -> Result<FollowUpId> {
        let op = self.operation_known(operation)?;
        if op.state != OperationState::Accepted {
            return Err(StoreError::State {
                operation,
                state: op.state,
                finding: op.found(),
            });
        }
        self.conn().execute(
            "INSERT OR IGNORE INTO follow_up (operation, kind, target, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![i(operation.0), kind.word(), target, T(at)],
        )?;
        let id: i64 = self.conn().query_row(
            "SELECT id FROM follow_up WHERE operation = ?1 AND kind = ?2",
            params![i(operation.0), kind.word()],
            |r| r.get(0),
        )?;
        Ok(FollowUpId(u(id)))
    }

    /// Every follow-up still pending, oldest first: the actor's next pass.
    pub fn pending_follow_ups(&self) -> Result<Vec<FollowUpRecord>> {
        self.follow_ups_where("state = 'pending'", [])
    }

    /// The follow-ups of one operation.
    pub fn follow_ups_of(&self, operation: OperationNumber) -> Result<Vec<FollowUpRecord>> {
        self.follow_ups_where("operation = ?1", [i(operation.0)])
    }

    /// Records a try that did not finish; the follow-up stays pending.
    pub fn follow_up_tried(&self, id: FollowUpId, at: Timestamp) -> Result<()> {
        self.touch_follow_up(
            "UPDATE follow_up SET tries = tries + 1, tried_at = ?1 WHERE id = ?2",
            id,
            at,
        )
    }

    /// Records that the follow-up succeeded.
    pub fn follow_up_done(&self, id: FollowUpId, at: Timestamp) -> Result<()> {
        self.touch_follow_up(
            "UPDATE follow_up SET state = 'done', tries = tries + 1, tried_at = ?1, done_at = ?1
             WHERE id = ?2",
            id,
            at,
        )
    }

    fn touch_follow_up(&self, sql: &str, id: FollowUpId, at: Timestamp) -> Result<()> {
        let n = self.conn().execute(sql, params![T(at), i(id.0)])?;
        if n == 0 {
            return Err(StoreError::NotFound(Missing::FollowUp));
        }
        Ok(())
    }

    fn follow_ups_where(
        &self,
        clause: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<FollowUpRecord>> {
        let sql = format!("SELECT {COLUMNS} FROM follow_up WHERE {clause} ORDER BY id");
        let mut st = self.conn().prepare_cached(&sql)?;
        let rows = st
            .query_map(args, record)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}
