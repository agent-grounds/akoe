//! The ledger tables: an operation's states in their transactions, recovery,
//! a finding, the caller key's partial unique index, and the generation each
//! fact records (§AR-store.3, §AR-ledger.5).

use akoe_model::payload::{Payload, SendPayload};
use akoe_model::{
    CallerKey, Finding, Generation, OperationKind, OperationNumber, OperationState, Outcome,
};

use super::common::{
    advance, at, inbound, mail_thread, msg, observe, own, p, reply, reply_hash, said,
};
use super::common::{store, stream};
use crate::{FollowUpKind, NewOperation, StoreError};

fn send(key: akoe_model::ConversationKey, caller: &str, body: &str) -> NewOperation {
    NewOperation {
        kind: OperationKind::Send,
        conversation: key,
        generation: None,
        caller_key: Some(p::<CallerKey>(caller)),
        unit: None,
        payload: Payload::Send(SendPayload {
            to: vec!["orders@supplier.example.org".into()],
            cc: Vec::new(),
            subject: Some("Order 12".into()),
            label: None,
            body: body.to_owned(),
            reply_to: None,
        }),
        uid: 1000,
        project: None,
        at: at("2026-12-01T09:00:00Z"),
    }
}

#[test]
fn operation_7_read_back_from_sent_leaves_the_generation_at_4() {
    // §AR-ledger.5's example: accepted at 3 moves to 4; its sent copy moves nothing.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    for n in 1..=3 {
        let m = msg(
            &format!("m{n}@example.com"),
            "bo@example.com",
            "2026-12-01T08:00:00Z",
        );
        observe(&tx, key, Some(unit), &inbound(&m)).unwrap();
    }
    let n = tx
        .admit(&reply(key, 3, "Thanks, Bo", "2026-12-01T09:00:00Z"))
        .unwrap();
    let native = p("akoe.7.3f9c@example.org");
    tx.freeze(n, b"To: bo@example.com\r\n\r\nThanks, Bo", Some(&native))
        .unwrap();
    tx.commit().unwrap();

    let tx = s.begin().unwrap();
    tx.mark_attempting(n, at("2026-12-01T09:00:01Z")).unwrap();
    tx.commit().unwrap();
    let tx = s.begin().unwrap();
    let g = advance(&tx, key);
    assert_eq!(g, Some(Generation(4)));
    tx.record_outcome(
        n,
        Outcome::Accepted,
        None,
        None,
        at("2026-12-01T09:00:02Z"),
        g,
    )
    .unwrap();
    tx.add_follow_up(
        n,
        FollowUpKind::SentFiling,
        "Sent",
        at("2026-12-01T09:00:02Z"),
    )
    .unwrap();
    // §AR-networks.4.1: accepted and not yet shown, so a list's copy of it never speaks.
    assert_eq!(tx.accepted_unshown_ids().unwrap(), [native.clone()].into());
    tx.commit().unwrap();

    let tx = s.begin().unwrap();
    let copy = msg(
        "akoe.7.3f9c@example.org",
        "owner@example.org",
        "2026-12-01T09:00:02Z",
    );
    let rec = observe(&tx, key, Some(unit), &own(&copy)).unwrap();
    assert_eq!(
        (rec.new, rec.generation, rec.operation),
        (true, None, Some(n))
    );
    assert_eq!(tx.generation(key).unwrap(), Generation(4));
    let op = tx.operation_known(n).unwrap();
    assert_eq!(
        (op.state, op.advanced),
        (OperationState::Accepted, Some(Generation(4)))
    );
    assert_eq!(op.unit, None);
    assert!(tx.accepted_unshown(key).unwrap().is_empty());
    assert!(tx.accepted_unshown_ids().unwrap().is_empty());
    // §AR-store.3: the follow-up an accepted operation owes, and its state.
    let f = tx.pending_follow_ups().unwrap();
    assert_eq!(
        (f.len(), f[0].kind, f[0].target.as_str()),
        (1, FollowUpKind::SentFiling, "Sent")
    );
    tx.follow_up_tried(f[0].id, at("2026-12-01T09:01:00Z"))
        .unwrap();
    tx.follow_up_done(f[0].id, at("2026-12-01T09:02:00Z"))
        .unwrap();
    assert!(tx.pending_follow_ups().unwrap().is_empty());
}

#[test]
fn an_echo_read_before_the_record_is_linked_and_the_acceptance_records_what_it_is_given() {
    // §AR-ledger.5.1: the ledger counts the echo, and its acceptance advances nothing.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-12-01T08:00:00Z");
    let n = tx
        .admit(&reply(chat, 0, "See you Friday", "2026-12-01T09:00:00Z"))
        .unwrap();
    tx.freeze(n, b"See you Friday", Some(&p("3EB0A1"))).unwrap();
    tx.mark_attempting(n, at("2026-12-01T09:00:01Z")).unwrap();
    let echo = said(
        "3EB0A1",
        "+15550100",
        "2026-12-01T09:00:01Z",
        "See you Friday",
    );
    let rec = observe(&tx, chat, None, &own(&echo)).unwrap();
    assert_eq!(
        (rec.generation, rec.operation),
        (Some(Generation(1)), Some(n))
    );
    tx.record_outcome(
        n,
        Outcome::Accepted,
        None,
        None,
        at("2026-12-01T09:00:02Z"),
        None,
    )
    .unwrap();
    assert_eq!(tx.generation(chat).unwrap(), Generation(1));
    assert_eq!(tx.operation_known(n).unwrap().advanced, None);
    // A generation the conversation is not at is refused, so no fact records a guess.
    let other = tx
        .admit(&reply(chat, 1, "Bye", "2026-12-01T09:01:00Z"))
        .unwrap();
    tx.mark_attempting(other, at("2026-12-01T09:01:01Z"))
        .unwrap();
    let wrong = Some(Generation(7));
    let e = tx.record_outcome(
        other,
        Outcome::Accepted,
        None,
        None,
        at("2026-12-01T09:01:02Z"),
        wrong,
    );
    assert!(matches!(e, Err(StoreError::Conflict(_))));
}

#[test]
fn recovery_moves_attempting_to_unknown_and_admitted_to_rejected() {
    // §AR-ledger.4 and §AR-store.3: recovery in one transaction; a finding is recorded once.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, _) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    let marked = tx
        .admit(&reply(key, 0, "a", "2026-12-01T09:00:00Z"))
        .unwrap();
    tx.mark_attempting(marked, at("2026-12-01T09:00:01Z"))
        .unwrap();
    let other = mail_thread(&tx, "2026-12-01T08:00:00Z").0;
    let admitted = tx
        .admit(&reply(other, 0, "b", "2026-12-01T09:00:00Z"))
        .unwrap();
    tx.commit().unwrap();

    let tx = s.begin().unwrap();
    let moved = tx.recover(at("2026-12-01T10:00:00Z")).unwrap();
    let states: Vec<_> = moved.iter().map(|r| (r.number, r.state)).collect();
    assert_eq!(
        states,
        [
            (marked, OperationState::Unknown),
            (admitted, OperationState::Rejected)
        ]
    );
    assert!(tx.recover(at("2026-12-01T10:00:00Z")).unwrap().is_empty());
    let b = tx.blocker(key).unwrap().unwrap();
    assert_eq!((b.operation, b.attempting), (marked, false));
    assert_eq!(tx.unresolved_operations().unwrap().len(), 1);
    let late = tx.record_outcome(
        marked,
        Outcome::Accepted,
        None,
        None,
        at("2026-12-01T10:00:01Z"),
        None,
    );
    assert!(matches!(late, Err(StoreError::State { .. })));

    let g = advance(&tx, key);
    tx.resolve(
        marked,
        Finding::Sent,
        1000,
        Some("in Sent"),
        at("2026-12-01T11:00:00Z"),
        g,
    )
    .unwrap();
    assert_eq!(
        tx.operation_known(marked).unwrap().advanced,
        Some(Generation(1))
    );
    let again = tx.resolve(
        marked,
        Finding::NotSent,
        1000,
        None,
        at("2026-12-01T11:00:01Z"),
        None,
    );
    let e = again.err().unwrap();
    assert_eq!(
        e.to_string(),
        format!("operation {} is unknown, found sent", marked.0)
    );
    let op = tx.operation_known(marked).unwrap();
    let f = op.finding.unwrap();
    assert_eq!(
        (f.finding, f.by_uid, f.evidence.as_deref()),
        (Finding::Sent, 1000, Some("in Sent"))
    );
    assert!(tx.blocker(key).unwrap().is_none());
    assert!(tx.unresolved_operations().unwrap().is_empty());
}

#[test]
fn a_caller_key_names_one_live_operation_and_a_failure_frees_it() {
    // §AR-store.3: a unique index on the caller key, partial over the live ones.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, _) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    let first = tx.admit(&send(key, "lead-12-outreach-1", "Hello")).unwrap();
    tx.mark_attempting(first, at("2026-12-01T09:00:01Z"))
        .unwrap();
    tx.record_outcome(
        first,
        Outcome::Rejected,
        None,
        Some("refused"),
        at("2026-12-01T09:00:02Z"),
        None,
    )
    .unwrap();
    let second = tx.admit(&send(key, "lead-12-outreach-1", "Hello")).unwrap();
    assert!(
        second > first,
        "a definite failure tried again is a new operation"
    );
    let third = tx.admit(&send(key, "lead-12-outreach-1", "Hello"));
    assert!(matches!(third, Err(StoreError::Conflict(_))));
    let newest = tx
        .operation_by_key(&p("lead-12-outreach-1"))
        .unwrap()
        .unwrap();
    assert_eq!(newest.number, second);
    assert_eq!(tx.operation_by_key(&p("lead-13")).unwrap(), None);
}

#[test]
fn an_operation_keeps_the_generation_and_identity_hash_the_lookup_reads() {
    // §AR-store.3: the (conversation, generation) lookup of §AR-ledger.2, which the
    // ledger makes over the descriptor's counter (§AR-ledger.2.1).
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, _) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    let n = tx
        .admit(&reply(key, 0, "Yes", "2026-12-01T09:00:00Z"))
        .unwrap();
    let ops = tx.operations_of(key).unwrap();
    assert_eq!(ops.len(), 1);
    let found = &ops[0];
    assert_eq!(
        (found.number, found.conversation, found.generation),
        (n, key, Some(Generation(0)))
    );
    assert_eq!(found.identity_hash, reply_hash("Yes"));
    let b = tx.blocker(key).unwrap().unwrap();
    assert!(b.attempting, "admitted is in flight");
    let missing = tx.mark_attempting(OperationNumber(99), at("2026-12-01T09:00:00Z"));
    assert!(matches!(missing, Err(StoreError::NotFound(_))));
}
