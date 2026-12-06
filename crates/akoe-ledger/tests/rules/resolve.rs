//! Resolving an `unknown`: a person's finding beside an outcome that stays
//! `unknown` (§AR-ledger.6, §FS-sending.3).

use akoe_ledger::{ResolveError, resolve};
use akoe_model::{Finding, Generation, OperationNumber, OperationState, Outcome};

use crate::fixtures::{Harness, answered, assert_accepted, refused, reply, send};
use crate::world::t;

async fn unknown_ten(h: &mut Harness) -> akoe_model::ConversationKey {
    let k = h.store.thread_at(3);
    h.next_unknown();
    answered(h.press(&reply(k, 3, "See you Monday")).await);
    k
}

/// §AR-ledger.6's example: operation 10 is `unknown`, and a message with its
/// `Message-ID` turns up in Sent, which Akoe shows as evidence and which
/// moved the generation. The next reply is still refused, naming 10; after
/// `akoe resolve mail-me 10 sent` the conversation accepts replies again,
/// without advancing a second time, and 10 asks for no one.
#[tokio::test]
async fn a_finding_of_sent_with_evidence() {
    let mut h = Harness::mail(10);
    let k = unknown_ten(&mut h).await;
    let message_id = h.store.op(10).native_id.clone().unwrap();
    let at = t("2026-10-13T14:10:00Z");
    h.store
        .observe(k, message_id.as_str(), "owner@example.org", at, None, None);
    assert_eq!(h.store.generation(k), Generation(4));
    let next = reply(k, 4, "Also, the invoice");
    assert_eq!(
        refused(h.press(&next).await),
        "blocked: operation 10 may have been accepted"
    );
    let resolved = resolve(&mut h.store, OperationNumber(10), Finding::Sent, 0, at).unwrap();
    assert!(resolved.recorded_now);
    assert_eq!(resolved.resolution.evidence, vec![message_id]);
    let op = h.store.op(10).clone();
    assert_eq!(op.state, OperationState::Unknown);
    assert!(!op.state.asks_for_a_person(op.finding()));
    assert_eq!(op.advanced_to, None);
    assert_eq!(h.store.generation(k), Generation(4));
    assert_accepted(h.press(&next).await, 11, true);
    let replay = answered(h.press(&reply(k, 3, "See you Monday")).await);
    assert_eq!(
        (replay.outcome, replay.found_sent),
        (Outcome::Accepted, true)
    );
    assert_eq!(replay.accepted_at, None);
}

/// §FS-sending.3's second example: the owner finds operation 10 sent with no
/// copy read back; the thread moves to the next generation and a draft made
/// before it is refused naming the finding.
#[tokio::test]
async fn a_finding_of_sent_advances_the_generation() {
    let mut h = Harness::mail(10);
    let k = unknown_ten(&mut h).await;
    resolve(
        &mut h.store,
        OperationNumber(10),
        Finding::Sent,
        0,
        t("2026-10-13T15:00:00Z"),
    )
    .unwrap();
    assert_eq!(h.store.generation(k), Generation(4));
    assert_eq!(h.store.op(10).advanced_to, Some(Generation(4)));
    assert_eq!(
        refused(h.press(&reply(k, 3, "Sorry, wrong date")).await),
        "stale: operation 10 was found sent"
    );
}

/// §FS-sending.3 and §FS-sending.5.4: `not-sent` unblocks the thread, does
/// not advance it, and frees the operation's generation, so the same words or
/// a corrected draft are a new operation.
#[tokio::test]
async fn a_finding_of_not_sent_frees_the_generation() {
    let mut h = Harness::mail(10);
    let k = unknown_ten(&mut h).await;
    resolve(
        &mut h.store,
        OperationNumber(10),
        Finding::NotSent,
        0,
        t("2026-10-13T15:00:00Z"),
    )
    .unwrap();
    assert_eq!(h.store.generation(k), Generation(3));
    assert_accepted(h.press(&reply(k, 3, "See you Monday")).await, 11, true);
    assert_eq!(h.attempts(), 2);
}

/// §AR-ledger.6 and §AR-ledger.3: a person's finding of `sent` on a mail sent
/// with `--label` notes the label for the thread's room, as acceptance would
/// (§FS-names.3.3); `unknown` notes nothing, and neither does `not-sent`.
#[tokio::test]
async fn a_finding_of_sent_notes_the_label_and_not_sent_does_not() {
    for (finding, labels) in [
        (Finding::Sent, vec!["suppliers".to_owned()]),
        (Finding::NotSent, vec![]),
    ] {
        let mut h = Harness::mail(41);
        h.next_unknown();
        let lead = send("lead-12-outreach-1", "40 sacks");
        assert_eq!(answered(h.press(&lead).await).outcome, Outcome::Unknown);
        let k = h.store.op(41).conversation;
        assert_eq!(h.store.state.conversations[&k].labels, Vec::<String>::new());
        let at = t("2026-10-13T15:00:00Z");
        resolve(&mut h.store, OperationNumber(41), finding, 0, at).unwrap();
        assert_eq!(h.store.state.conversations[&k].labels, labels, "{finding}");
    }
}

/// §FS-sending.7's example and §AR-store.3: a key whose newest operation is
/// `unknown` answers `unknown`; once found `not-sent`, the same key and
/// payload are tried again as a new operation in the same conversation.
#[tokio::test]
async fn a_finding_of_not_sent_frees_the_key() {
    let mut h = Harness::mail(41);
    let lead = send("lead-12-outreach-1", "40 sacks");
    h.next_unknown();
    assert_eq!(answered(h.press(&lead).await).outcome, Outcome::Unknown);
    assert_eq!(answered(h.press(&lead).await).outcome, Outcome::Unknown);
    resolve(
        &mut h.store,
        OperationNumber(41),
        Finding::NotSent,
        0,
        t("2026-10-13T15:00:00Z"),
    )
    .unwrap();
    assert_accepted(h.press(&lead).await, 42, true);
    assert_eq!(h.store.op(41).conversation, h.store.op(42).conversation);
}

/// §AR-ledger.6: only an `unknown` operation takes a finding, once.
#[tokio::test]
async fn what_cannot_be_resolved() {
    let mut h = Harness::mail(10);
    let k = unknown_ten(&mut h).await;
    let now = t("2026-10-13T15:00:00Z");
    assert_eq!(
        resolve(&mut h.store, OperationNumber(99), Finding::Sent, 0, now),
        Err(ResolveError::NotFound(OperationNumber(99)))
    );
    resolve(&mut h.store, OperationNumber(10), Finding::NotSent, 0, now).unwrap();
    let again = resolve(&mut h.store, OperationNumber(10), Finding::NotSent, 0, now).unwrap();
    assert!(!again.recorded_now);
    assert!(matches!(
        resolve(&mut h.store, OperationNumber(10), Finding::Sent, 0, now),
        Err(ResolveError::AlreadyFound { .. })
    ));
    assert_accepted(h.press(&reply(k, 3, "Tuesday then")).await, 11, true);
    assert!(matches!(
        resolve(&mut h.store, OperationNumber(11), Finding::Sent, 0, now),
        Err(ResolveError::NotUnknown { .. })
    ));
}
