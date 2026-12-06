//! The `operation` table read back: one row per operation with the fields of
//! §AR-ledger.1, and the follow-ups each owes (§AR-store.3).
//!
//! An operation's kind and caller are its origin, which `attention` shows for
//! an unresolved one whoever started it, so origin has no column of its own.
//! After a purge an operation keeps its identity hash, so an identical request
//! is still found, and loses its payload and frozen bytes (§AR-store.5).

use std::collections::BTreeSet;

use akoe_model::payload::{IdentityHash, Payload};
use akoe_model::{
    CallerKey, ConversationKey, Finding, Generation, NativeId, OperationKind, OperationNumber,
    OperationState, Outcome, ProjectName, Timestamp,
};
use rusqlite::Row;

use crate::codec::{J, S, T, W, i, u, u32_of};
use crate::error::{Missing, Result, StoreError};
use crate::store::Tx;
use crate::unit::UnitId;

/// An operation as the ledger recorded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationRecord {
    /// Its number, per account and increasing.
    pub number: OperationNumber,
    /// Reply or send.
    pub kind: OperationKind,
    /// Its state.
    pub state: OperationState,
    /// When it was admitted.
    pub admitted_at: Timestamp,
    /// When it was marked for its attempt.
    pub attempting_at: Option<Timestamp>,
    /// When its outcome was recorded.
    pub outcome_at: Option<Timestamp>,
    /// The conversation it goes into, which every operation names.
    pub conversation: ConversationKey,
    /// The generation of a reply or a `--reply-to` send.
    pub generation: Option<Generation>,
    /// A send's caller key.
    pub caller_key: Option<CallerKey>,
    /// Its unit: for a reply, the unit that was newest when it was admitted;
    /// for a chat send, the unit its message joined once accepted.
    pub unit: Option<UnitId>,
    /// The hash of its identity, kept through a purge.
    pub identity_hash: IdentityHash,
    /// Its payload; none after a purge.
    pub payload: Option<Payload>,
    /// The frozen bytes the adapter submits; none after a purge.
    pub frozen: Option<Vec<u8>>,
    /// The native id Akoe assigned before submission.
    pub native_id: Option<NativeId>,
    /// The network's own id for the message.
    pub network_id: Option<NativeId>,
    /// The caller's uid, as evidence (§AR-overview.2).
    pub uid: u32,
    /// The `--as` project, provenance only.
    pub project: Option<ProjectName>,
    /// The diagnosis of a `rejected` or `unknown` outcome.
    pub diagnosis: Option<String>,
    /// A person's finding on an `unknown`.
    pub finding: Option<FindingRecord>,
    /// The generation its acceptance or a finding of `sent` advanced the
    /// conversation to.
    pub advanced: Option<Generation>,
    /// When a purge deleted its words.
    pub purged_at: Option<Timestamp>,
}

impl OperationRecord {
    /// Its outcome, once final.
    pub fn outcome(&self) -> Option<Outcome> {
        self.state.outcome()
    }

    /// Its finding, if any.
    pub fn found(&self) -> Option<Finding> {
        self.finding.as_ref().map(|f| f.finding)
    }
}

/// A person's finding and the evidence it was made on (§AR-ledger.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingRecord {
    /// `sent` or `not-sent`.
    pub finding: Finding,
    /// When it was recorded.
    pub at: Timestamp,
    /// The uid that ran `akoe resolve`.
    pub by_uid: u32,
    /// The evidence Akoe showed beside the operation.
    pub evidence: Option<String>,
}

pub(crate) const COLUMNS: &str = "number, kind, state, admitted_at, attempting_at, outcome_at,
    conversation, generation, caller_key, unit, identity_hash, payload, frozen, native_id,
    network_id, uid, project, diagnosis, finding, finding_at, finding_by, evidence, advanced,
    purged_at";

pub(crate) fn record(r: &Row<'_>) -> rusqlite::Result<OperationRecord> {
    let hash: Vec<u8> = r.get(10)?;
    let finding: Option<W<Finding>> = r.get(18)?;
    Ok(OperationRecord {
        number: OperationNumber(u(r.get(0)?)),
        kind: r.get::<_, W<OperationKind>>(1)?.0,
        state: r.get::<_, W<OperationState>>(2)?.0,
        admitted_at: r.get::<_, T>(3)?.0,
        attempting_at: r.get::<_, Option<T>>(4)?.map(|t| t.0),
        outcome_at: r.get::<_, Option<T>>(5)?.map(|t| t.0),
        conversation: ConversationKey(u(r.get(6)?)),
        generation: r.get::<_, Option<i64>>(7)?.map(|g| Generation(u(g))),
        caller_key: r.get::<_, Option<S<CallerKey>>>(8)?.map(|s| s.0),
        unit: r.get::<_, Option<i64>>(9)?.map(|n| UnitId(u(n))),
        identity_hash: IdentityHash(hash.try_into().unwrap_or([0; 32])),
        payload: r.get::<_, Option<J<Payload>>>(11)?.map(|j| j.0),
        frozen: r.get(12)?,
        native_id: r.get::<_, Option<S<NativeId>>>(13)?.map(|s| s.0),
        network_id: r.get::<_, Option<S<NativeId>>>(14)?.map(|s| s.0),
        uid: u32_of(r.get(15)?),
        project: r.get::<_, Option<S<ProjectName>>>(16)?.map(|s| s.0),
        diagnosis: r.get(17)?,
        finding: match finding {
            Some(w) => Some(FindingRecord {
                finding: w.0,
                at: r.get::<_, T>(19)?.0,
                by_uid: u32_of(r.get(20)?),
                evidence: r.get(21)?,
            }),
            None => None,
        },
        advanced: r.get::<_, Option<i64>>(22)?.map(|g| Generation(u(g))),
        purged_at: r.get::<_, Option<T>>(23)?.map(|t| t.0),
    })
}

impl Tx<'_> {
    /// The operation `number`.
    pub fn operation(&self, number: OperationNumber) -> Result<Option<OperationRecord>> {
        Ok(self.operations_where("number = ?1", [i(number.0)])?.pop())
    }

    /// The operation `number`, which must exist.
    pub fn operation_known(&self, number: OperationNumber) -> Result<OperationRecord> {
        self.operation(number)?
            .ok_or(StoreError::NotFound(Missing::Operation))
    }

    /// The newest operation with `key`, which the lookup and `akoe operation
    /// --key` read: a definite failure tried again under it is a new one
    /// (§AR-store.3, §FS-sending.7).
    pub fn operation_by_key(&self, key: &CallerKey) -> Result<Option<OperationRecord>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM operation WHERE caller_key = ?1 ORDER BY number DESC LIMIT 1"
        );
        let mut st = self.conn().prepare_cached(&sql)?;
        let mut rows = st.query([S(key)])?;
        Ok(match rows.next()? {
            Some(r) => Some(record(r)?),
            None => None,
        })
    }

    /// Every operation of `key`'s merge set, by number: the Blocked step reads
    /// them all (§AR-store.2).
    pub fn operations_of(&self, key: ConversationKey) -> Result<Vec<OperationRecord>> {
        let clause = format!("conversation IN {}", self.set_list(key)?);
        self.operations_where(&clause, [])
    }

    /// Every `unknown` operation with no finding, whoever started it, which
    /// `attention` lists and `status` counts (§AR-rpc.2.4).
    pub fn unresolved_operations(&self) -> Result<Vec<OperationRecord>> {
        self.operations_where("state = 'unknown' AND finding IS NULL", [])
    }

    /// The accepted operations of `key`'s set that no observed message is
    /// correlated with yet: Akoe's own message no read has shown, which a mail
    /// answer reports from its frozen bytes (§AR-forge.2, §AR-networks.4).
    pub fn accepted_unshown(&self, key: ConversationKey) -> Result<Vec<OperationRecord>> {
        let clause = format!(
            "conversation IN {} AND state = 'accepted'
             AND NOT EXISTS (SELECT 1 FROM observed o WHERE o.operation = number)",
            self.set_list(key)?
        );
        self.operations_where(&clause, [])
    }

    /// The native ids of the accepted operations no observed message is
    /// correlated with yet, in every conversation of the account: Akoe's own
    /// messages no read has shown, whose list copy a read leaves out
    /// (§AR-networks.4.1).
    pub fn accepted_unshown_ids(&self) -> Result<BTreeSet<NativeId>> {
        let mut st = self.conn().prepare_cached(
            "SELECT native_id FROM operation
             WHERE state = 'accepted' AND native_id IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM observed o WHERE o.operation = number)",
        )?;
        let ids = st
            .query_map([], |r| r.get::<_, S<NativeId>>(0))?
            .map(|r| r.map(|s| s.0))
            .collect::<rusqlite::Result<BTreeSet<NativeId>>>()?;
        Ok(ids)
    }

    pub(crate) fn operations_where(
        &self,
        clause: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<OperationRecord>> {
        let sql = format!("SELECT {COLUMNS} FROM operation WHERE {clause} ORDER BY number");
        let mut st = self.conn().prepare_cached(&sql)?;
        let ops = st
            .query_map(args, record)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ops)
    }
}
