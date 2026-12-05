//! What Akoe never does when sending: one test per bullet of §FS-sending.9.

use akoe_ledger::follow_up;
use akoe_ledger::{Admission, Answer, LedgerError, mark, recover};
use akoe_model::{Generation, OperationNumber, OperationState, Outcome};
use akoe_net::send::{Attempt, Transient};

use crate::fixtures::{Harness, answered, assert_accepted, refused, reply, send};
use crate::world::t;

/// §FS-sending.9: "It never makes a second attempt for an operation." Neither
/// a replay, a second mark, nor recovery submits an operation twice.
#[tokio::test]
async fn never_a_second_attempt_for_an_operation() {
    let mut h = Harness::mail(7);
    let k = h.store.thread_at(3);
    let request = reply(k, 3, "Thanks, confirmed.");
    assert_accepted(h.press(&request).await, 7, true);
    assert_accepted(h.press(&request).await, 7, false);
    let again = mark(&mut h.store, OperationNumber(7), t("2026-10-13T15:00:00Z"));
    assert!(matches!(again, Err(LedgerError::WrongState { .. })));
    let recovered = recover(&mut h.store, t("2026-10-13T15:00:00Z")).unwrap();
    assert!(recovered.unknown.is_empty() && recovered.rejected.is_empty());
    assert_eq!(h.attempts(), 1);
}

/// §FS-sending.9: "It never attempts on a thread that has an `unknown`
/// operation." Every other reply, and a `--reply-to` send, is refused naming
/// it, as §FS-sending.3's example says.
#[tokio::test]
async fn never_attempts_on_a_thread_with_an_unknown_operation() {
    let mut h = Harness::mail(10);
    let k = h.store.thread_at(3);
    h.next_unknown();
    h.press(&reply(k, 3, "See you Monday")).await;
    let other = refused(h.press(&reply(k, 3, "Sorry, wrong date")).await);
    assert_eq!(other, "blocked: operation 10 may have been accepted");
    let mut reply_to = send("lead-3-follow-up", "Any news?");
    if let akoe_ledger::Asked::Send { payload, .. } = &mut reply_to.asked {
        payload.reply_to = Some(crate::fixtures::descriptor(k, 3));
    }
    let blocked = refused(h.press(&reply_to).await);
    assert_eq!(blocked, "blocked: operation 10 may have been accepted");
    assert_eq!(h.attempts(), 1);
}

/// §FS-sending.9: "It never reports success before the network's known
/// acceptance." An admitted or attempting operation has no answer, a request
/// identical to it joins it, and an attempt that got no acknowledgement is
/// answered `unknown`.
#[tokio::test]
async fn never_reports_success_before_acceptance() {
    let mut h = Harness::mail(12);
    let k = h.store.thread_at(6);
    let request = reply(k, 6, "See you Monday");
    let Admission::Admitted { number, .. } = h.admit(&request) else {
        panic!("not admitted");
    };
    assert_eq!(Answer::of(h.store.op(12), None, false), None);
    assert_eq!(h.admit(&request), Admission::Join(number));
    mark(&mut h.store, number, t("2026-10-13T15:00:00Z")).unwrap();
    assert_eq!(h.store.op(12).state, OperationState::Attempting);
    assert_eq!(Answer::of(h.store.op(12), None, false), None);
    assert_eq!(h.admit(&request), Admission::Join(number));
    let unknown = Attempt::Unknown {
        why: "timeout after the final .".into(),
    };
    let account = h.account.clone();
    let answer = akoe_ledger::record(
        &mut h.store,
        &account,
        number,
        &unknown,
        t("2026-10-13T15:01:00Z"),
    )
    .unwrap();
    assert_eq!(answer.outcome, Outcome::Unknown);
    assert_eq!(answer.accepted_at, None);
    assert_eq!(h.store.generation(k), Generation(6));
}

/// §FS-sending.9: "It never admits a never-sent draft older than its thread."
/// The refusal names the newer message, and nothing is written or sent; on
/// mail its words are read after the transaction (§FS-sending.5.3).
#[tokio::test]
async fn never_admits_a_never_sent_draft_older_than_its_thread() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(1);
    h.store
        .observe_at(k, "<m@supplier.example.org>", t("2026-10-13T10:00:00Z"));
    let commits = h.store.commits;
    let admission = h.press(&reply(k, 1, "I accept €100")).await;
    let Admission::Refused(r) = admission else {
        panic!("not refused: {admission:?}");
    };
    assert_eq!(
        r.refusal.to_string(),
        "stale: newer message from orders@supplier.example.org at 2026-10-13T10:00:00Z"
    );
    assert_eq!(
        r.read_words_of.unwrap().as_str(),
        "<m@supplier.example.org>"
    );
    assert!(h.store.state.operations.is_empty());
    assert_eq!(h.store.commits, commits);
    assert_eq!(h.attempts(), 0);
}

/// §FS-sending.9: "It never changes an admitted operation's payload." The same
/// key with another body is refused naming the part that differs, and the
/// bytes submitted are the ones frozen at admission (§FS-interfaces.4.1).
#[tokio::test]
async fn never_changes_an_admitted_payload() {
    let mut h = Harness::mail(41);
    let first = send("lead-12-outreach-1", "We would like 40 sacks.");
    let Admission::Admitted { number, .. } = h.admit(&first) else {
        panic!("not admitted");
    };
    let frozen_at_admission = h.store.op(41).frozen.clone();
    let changed = send("lead-12-outreach-1", "We would like 50 sacks.");
    assert_eq!(
        refused(h.admit(&changed)),
        "key lead-12-outreach-1 is operation 41 with a different body"
    );
    let frozen = mark(&mut h.store, number, t("2026-10-13T14:02:00Z")).unwrap();
    assert_eq!(Some(frozen.bytes), frozen_at_admission);
    assert_eq!(
        h.store.op(41).payload,
        Some(akoe_model::payload::Payload::Send(match first.asked {
            akoe_ledger::Asked::Send { payload, .. } => payload,
            _ => unreachable!(),
        }))
    );
}

/// §FS-sending.9: "It never sends again to repair something that failed after
/// acceptance." A failed label is applied again by a follow-up, and no second
/// submission is made (§AR-ledger.3's example).
#[tokio::test]
async fn never_sends_again_to_repair_a_failure_after_acceptance() {
    let mut h = Harness::mail(41);
    h.account.filing = akoe_ledger::Filing {
        sent_folder: None,
        server_labels: true,
    };
    let lead = send("lead-12-outreach-1", "We would like 40 sacks.");
    assert_accepted(h.press(&lead).await, 41, true);
    h.net
        .script()
        .follow_ups
        .push_back(Err(Transient("STORE +X-GM-LABELS cut off".into())));
    let sender = h.set.sender.as_deref_mut().unwrap();
    let pass = follow_up::pass(&mut h.store, sender, &h.clock)
        .await
        .unwrap();
    assert_eq!((pass.done, pass.pending), (0, 1));
    assert_eq!(h.store.op(41).state, OperationState::Accepted);
    let sender = h.set.sender.as_deref_mut().unwrap();
    let pass = follow_up::pass(&mut h.store, sender, &h.clock)
        .await
        .unwrap();
    assert_eq!((pass.done, pass.pending), (1, 0));
    assert_eq!(h.net.script().followed_up.len(), 2);
    assert_eq!(h.attempts(), 1);
}

/// §FS-sending.9: "It never sends because something was received." Messages
/// arriving move the generation and nothing else: no operation, no
/// submission, whatever pass runs after (§FS-record.5).
#[tokio::test]
async fn never_sends_because_something_was_received() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(2);
    h.store
        .observe_at(k, "<ask@supplier.example.org>", t("2026-10-13T10:00:00Z"));
    assert_eq!(h.store.generation(k), Generation(3));
    recover(&mut h.store, t("2026-10-13T10:01:00Z")).unwrap();
    let sender = h.set.sender.as_deref_mut().unwrap();
    follow_up::pass(&mut h.store, sender, &h.clock)
        .await
        .unwrap();
    assert!(h.store.state.operations.is_empty());
    assert_eq!(h.attempts(), 0);
}

/// §FS-sending.9: "It never resubmits on its own: Akoe has no retry loop."
/// A rejected and an unknown attempt are each one submission; recovery and
/// follow-up passes after them submit nothing.
#[tokio::test]
async fn never_resubmits_on_its_own() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(3);
    h.next_attempt(Attempt::Rejected {
        why: "550 at RCPT TO".into(),
    });
    let rejected = answered(h.press(&reply(k, 3, "Thanks")).await);
    assert_eq!(rejected.outcome, Outcome::Rejected);
    h.next_unknown();
    let unknown = answered(h.press(&reply(k, 3, "Thanks, confirmed.")).await);
    assert_eq!(unknown.outcome, Outcome::Unknown);
    recover(&mut h.store, t("2026-10-13T16:00:00Z")).unwrap();
    let sender = h.set.sender.as_deref_mut().unwrap();
    follow_up::pass(&mut h.store, sender, &h.clock)
        .await
        .unwrap();
    assert_eq!(h.attempts(), 2);
    assert_eq!(h.store.op(1).state, OperationState::Rejected);
    assert_eq!(h.store.op(2).state, OperationState::Unknown);
}
