//! The ledger's rows read from and written to the store's: an operation, a
//! follow-up, the fact a stale refusal names, a conversation with its merge
//! set (§AR-store.2, §AR-store.3).
//!
//! A unit is a stream unit's key to the ledger and the store's own row id to
//! the store, translated through the record; a native thread's one unit is
//! the thread itself, and the ledger names none (§AR-store.3). A finding's
//! evidence, the native ids Akoe showed beside it (§FS-sending.3), is kept as
//! a JSON list in its text column.

use akoe_ledger::{
    Caller, ConversationRow, FollowUpId, FollowUpRow, GenerationFact, OperationRecord, Resolution,
    StoreError,
};
use akoe_model::diagnosis::StaleCause;
use akoe_model::{ConversationKey, NativeId};
use akoe_net::send::FollowUpKind;
use akoe_store::{ConversationVenue, FindingRecord, FollowUpRecord, StaleFact, Tx};

/// A store failure as the ledger reports it; the store's errors name keys and
/// counts only, never content (§AR-overview.6).
pub(super) fn fail(e: akoe_store::StoreError) -> StoreError {
    StoreError(e.to_string())
}

/// The conversation `key` with its merge set, canonical first, and for a
/// stream its newest unit (§AR-store.2, §AR-forge.4).
pub(super) fn conversation(
    tx: &Tx<'_>,
    key: ConversationKey,
) -> akoe_store::Result<Option<ConversationRow>> {
    let Some(rec) = tx.conversation(key)? else {
        return Ok(None);
    };
    let mut set = tx.set_members(key)?;
    set.sort_by_key(|k| (*k != rec.canonical, *k));
    let stream = match &rec.venue {
        ConversationVenue::Stream(s) => Some(s.clone()),
        _ => None,
    };
    let newest_unit = match (&stream, tx.newest_unit(key)?) {
        (Some(_), Some(unit)) => tx.unit_key(unit)?,
        _ => None,
    };
    Ok(Some(ConversationRow {
        key,
        set,
        generation: rec.generation,
        reported: rec.reported,
        stream,
        newest_unit,
    }))
}

/// The fact the store found first past a draft's generation, as the ledger
/// names it (§AR-ledger.2 step 5).
pub(super) fn generation_fact(fact: StaleFact) -> Result<GenerationFact, StoreError> {
    let named = fact.native_id.or(fact.message);
    Ok(match fact.cause {
        StaleCause::Message {
            author,
            unit,
            at,
            words,
        } => GenerationFact::Message {
            native_id: named.ok_or_else(|| StoreError("a message fact names no message".into()))?,
            author,
            unit,
            at,
            words,
        },
        StaleCause::Revision {
            author,
            unit,
            at,
            words,
        } => GenerationFact::Revision {
            author,
            unit,
            at,
            words,
        },
        StaleCause::Tombstone {
            author,
            unit,
            at,
            shown,
        } => GenerationFact::Tombstone {
            author,
            unit,
            at,
            deletion_text: (shown != akoe_model::message::MESSAGE_DELETED).then_some(shown),
        },
        StaleCause::Accepted { operation, .. } => GenerationFact::Accepted(operation),
        StaleCause::FoundSent { operation } => GenerationFact::FoundSent(operation),
        StaleCause::Merge { other, found_at } => GenerationFact::Merge { other, found_at },
    })
}

/// Every operation on the set's conversations, by number.
pub(super) fn operations_on(
    tx: &Tx<'_>,
    set: &[ConversationKey],
) -> Result<Vec<OperationRecord>, StoreError> {
    let Some(key) = set.first() else {
        return Ok(Vec::new());
    };
    let ops = tx.operations_of(*key).map_err(fail)?;
    ops.into_iter()
        .filter(|op| set.contains(&op.conversation))
        .map(|op| to_ledger(tx, op))
        .collect()
}

/// A store operation as the ledger reads it.
pub(super) fn to_ledger(
    tx: &Tx<'_>,
    op: akoe_store::OperationRecord,
) -> Result<OperationRecord, StoreError> {
    let unit = match op.unit {
        Some(id) => tx.unit_key(id).map_err(fail)?,
        None => None,
    };
    let resolution = match op.finding {
        Some(f) => Some(Resolution {
            finding: f.finding,
            at: f.at,
            by_uid: f.by_uid,
            evidence: evidence_of(f.evidence.as_deref())?,
        }),
        None => None,
    };
    Ok(OperationRecord {
        number: op.number,
        kind: op.kind,
        state: op.state,
        conversation: op.conversation,
        generation: op.generation,
        key: op.caller_key,
        unit,
        identity: op.identity_hash,
        payload: op.payload,
        frozen: op.frozen,
        native_id: op.native_id,
        network_id: op.network_id,
        caller: Caller {
            uid: op.uid,
            as_project: op.project,
        },
        diagnosis: op.diagnosis,
        resolution,
        advanced_to: op.advanced,
        admitted_at: op.admitted_at,
        attempted_at: op.attempting_at,
        outcome_at: op.outcome_at,
    })
}

/// A thread's one unit, which the ledger names no key for but the
/// operation's row records, so a purge of the thread finds its operations
/// (§AR-store.3, §AR-store.5.1); none on a stream, whose unit the ledger names.
fn thread_unit(
    tx: &Tx<'_>,
    key: ConversationKey,
) -> Result<Option<akoe_store::UnitId>, StoreError> {
    let venue = tx.conversation_known(key).map_err(fail)?.venue;
    if matches!(venue, ConversationVenue::Stream(_)) {
        return Ok(None);
    }
    tx.newest_unit(key).map_err(fail)
}

/// A ledger operation as the store writes it; a purge's mark is the store's
/// own and is never written from here.
pub(super) fn to_store(
    tx: &Tx<'_>,
    op: &OperationRecord,
) -> Result<akoe_store::OperationRecord, StoreError> {
    let unit = match &op.unit {
        Some(key) => Some(
            tx.stream_unit(key)
                .map_err(fail)?
                .ok_or_else(|| StoreError(format!("operation {} names no unit", op.number)))?,
        ),
        None => thread_unit(tx, op.conversation)?,
    };
    let finding = match &op.resolution {
        Some(r) => Some(FindingRecord {
            finding: r.finding,
            at: r.at,
            by_uid: r.by_uid,
            evidence: Some(evidence_text(&r.evidence)?),
        }),
        None => None,
    };
    Ok(akoe_store::OperationRecord {
        number: op.number,
        kind: op.kind,
        state: op.state,
        admitted_at: op.admitted_at,
        attempting_at: op.attempted_at,
        outcome_at: op.outcome_at,
        conversation: op.conversation,
        generation: op.generation,
        caller_key: op.key.clone(),
        unit,
        identity_hash: op.identity,
        payload: op.payload.clone(),
        frozen: op.frozen.clone(),
        native_id: op.native_id.clone(),
        network_id: op.network_id.clone(),
        uid: op.caller.uid,
        project: op.caller.as_project.clone(),
        diagnosis: op.diagnosis.clone(),
        finding,
        advanced: op.advanced_to,
        purged_at: None,
    })
}

fn evidence_text(ids: &[NativeId]) -> Result<String, StoreError> {
    let ids: Vec<&str> = ids.iter().map(NativeId::as_str).collect();
    serde_json::to_string(&ids).map_err(|e| StoreError(format!("evidence: {e}")))
}

fn evidence_of(text: Option<&str>) -> Result<Vec<NativeId>, StoreError> {
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    let ids: Vec<String> =
        serde_json::from_str(text).map_err(|_| StoreError("evidence is not a list".into()))?;
    ids.iter()
        .map(|id| {
            id.parse()
                .map_err(|_| StoreError("evidence holds no native id".into()))
        })
        .collect()
}

/// A follow-up's kind and target as the store keeps them (§AR-store.3).
pub(super) fn follow_up_kind(kind: &FollowUpKind) -> (akoe_store::FollowUpKind, &str) {
    match kind {
        FollowUpKind::SentFiling { folder } => (akoe_store::FollowUpKind::SentFiling, folder),
        FollowUpKind::Label { label } => (akoe_store::FollowUpKind::Label, label),
    }
}

/// A pending follow-up as the ledger hands it to the sender.
pub(super) fn follow_up_row(r: FollowUpRecord) -> FollowUpRow {
    let kind = match r.kind {
        akoe_store::FollowUpKind::SentFiling => FollowUpKind::SentFiling { folder: r.target },
        akoe_store::FollowUpKind::Label => FollowUpKind::Label { label: r.target },
    };
    FollowUpRow {
        id: FollowUpId(r.id.0),
        operation: r.operation,
        kind,
    }
}
