//! The attempt bracketed by two transactions, the kill points between them,
//! and recovery, which never resubmits (§AR-ledger.3, §AR-ledger.4,
//! §AR-testing.5).

use std::ops::ControlFlow;

use akoe_ledger::{
    Admission, Answer, Joiners, KillPoint, KillSwitch, LedgerError, attempt, follow_up, mark,
    record, recover,
};
use akoe_model::operation::{STOPPED_BEFORE_ATTEMPT, STOPPED_DURING_ATTEMPT};
use akoe_model::{ConversationId, Generation, OperationNumber, OperationState, Outcome};
use akoe_net::send::{Attempt, FollowUpKind};

use crate::fixtures::{Harness, answered, assert_accepted, refused, reply, send};
use crate::world::t;

/// Stops the work at one kill point, as `AKOE_KILL_AT` does.
struct KillAt(KillPoint);

impl KillSwitch for KillAt {
    fn reached(&mut self, at: KillPoint) -> ControlFlow<()> {
        if at == self.0 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

async fn killed(h: &mut Harness, request: &akoe_ledger::Request, at: KillPoint) {
    let result = h.press_with(request, &mut KillAt(at)).await;
    assert_eq!(result, Err(LedgerError::Killed(at)));
}

/// §AR-ledger.4's example: killed between the mark and the submission, the
/// operation becomes `unknown`, "Akoe stopped during the attempt", and its
/// thread is blocked until a person resolves it; nothing was submitted.
#[tokio::test]
async fn killed_after_the_mark_is_unknown() {
    let mut h = Harness::mail(12);
    let k = h.store.thread_at(3);
    let request = reply(k, 3, "See you Monday");
    killed(&mut h, &request, KillPoint::AfterMark).await;
    assert_eq!(h.store.op(12).state, OperationState::Attempting);
    let recovered = recover(&mut h.store, t("2026-10-13T15:00:00Z")).unwrap();
    assert_eq!(recovered.unknown, vec![akoe_model::OperationNumber(12)]);
    assert_eq!(h.store.op(12).state, OperationState::Unknown);
    assert_eq!(
        h.store.op(12).diagnosis.as_deref(),
        Some(STOPPED_DURING_ATTEMPT)
    );
    assert_eq!(answered(h.press(&request).await).outcome, Outcome::Unknown);
    assert_eq!(
        refused(h.press(&reply(k, 3, "Other words")).await),
        "blocked: operation 12 may have been accepted"
    );
    assert_eq!(h.attempts(), 0);
}

/// §AR-ledger.4: killed after admission and before the mark, the operation
/// becomes `rejected`, "not attempted", and the same request goes on as a new
/// operation (§FS-sending.5.1).
#[tokio::test]
async fn killed_after_admission_is_rejected_as_not_attempted() {
    let mut h = Harness::mail(12);
    let k = h.store.thread_at(3);
    let request = reply(k, 3, "See you Monday");
    killed(&mut h, &request, KillPoint::AfterAdmit).await;
    let recovered = recover(&mut h.store, t("2026-10-13T15:00:00Z")).unwrap();
    assert_eq!(recovered.rejected, vec![akoe_model::OperationNumber(12)]);
    assert_eq!(
        h.store.op(12).diagnosis.as_deref(),
        Some(STOPPED_BEFORE_ATTEMPT)
    );
    assert_accepted(h.press(&request).await, 13, true);
    assert_eq!(h.attempts(), 1);
}

/// §AR-testing.5's example: with the kill after the submission, the peer
/// received the message and the outcome was never recorded; after recovery
/// the operation is `unknown` and a second identical request submits nothing.
#[tokio::test]
async fn killed_after_the_submission_is_unknown_and_never_resubmitted() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(3);
    let request = reply(k, 3, "Thanks, confirmed.");
    killed(&mut h, &request, KillPoint::AfterSubmit).await;
    assert_eq!(h.attempts(), 1);
    recover(&mut h.store, t("2026-10-13T15:00:00Z")).unwrap();
    assert_eq!(answered(h.press(&request).await).outcome, Outcome::Unknown);
    assert_eq!(h.attempts(), 1);
}

/// §AR-ledger.3: the record is one transaction, so a kill before it commits
/// loses all of it, the outcome and the generation alike.
#[tokio::test]
async fn killed_before_the_outcome_commits_loses_the_whole_record() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(3);
    killed(
        &mut h,
        &reply(k, 3, "Thanks"),
        KillPoint::BeforeOutcomeCommit,
    )
    .await;
    assert_eq!(h.store.op(1).state, OperationState::Attempting);
    assert_eq!(h.store.generation(k), Generation(3));
    recover(&mut h.store, t("2026-10-13T15:00:00Z")).unwrap();
    assert_eq!(h.store.op(1).state, OperationState::Unknown);
    for point in KillPoint::ALL {
        assert_eq!(KillPoint::from_name(point.name()), Some(point));
    }
}

/// §AR-ledger.2 step 8 and §AR-ledger.3: a new mail creates its conversation
/// with the assigned `Message-ID` as an alias; its acceptance advances the
/// generation once, records the generation it advanced to, owes the Sent
/// filing, and notes its label for the thread's room.
#[tokio::test]
async fn a_new_mail_is_admitted_into_a_conversation_and_accepted() {
    let mut h = Harness::mail(41);
    let answer = answered(h.press(&send("lead-12-outreach-1", "40 sacks")).await);
    assert_eq!(answer.outcome, Outcome::Accepted);
    assert!(answer.attempted_now && answer.accepted_at.is_some());
    let op = h.store.op(41).clone();
    let conv = &h.store.state.conversations[&op.conversation];
    assert_eq!(answer.conversation, Some(conv.reported.clone()));
    assert_eq!(conv.reported, "k1".parse::<ConversationId>().unwrap());
    assert_eq!(conv.aliases, vec![op.native_id.clone().unwrap()]);
    assert_eq!(conv.labels, vec!["suppliers".to_owned()]);
    assert_eq!(op.advanced_to, Some(Generation(1)));
    assert_eq!(h.store.generation(op.conversation), Generation(1));
    let (filing, done) = &h.store.state.follow_ups[0];
    assert!(!done);
    let sent = FollowUpKind::SentFiling {
        folder: "Sent".into(),
    };
    assert_eq!(filing.kind, sent);
    // A pending follow-up stays pending through recovery (§AR-ledger.4).
    recover(&mut h.store, t("2026-10-13T15:00:00Z")).unwrap();
    assert!(!h.store.state.follow_ups[0].1);
}

/// §AR-ledger.2 step 8: a reply's assigned `Message-ID` joins the aliases of
/// the conversation it answers, so its Sent copy joins it on the next read
/// though its headers name none of the thread's ids (§AR-networks.4.1).
#[tokio::test]
async fn a_replys_message_id_joins_its_conversations_aliases() {
    let mut h = Harness::mail(41);
    let k = h.store.thread_at(2);
    assert_accepted(h.press(&reply(k, 2, "Thanks")).await, 41, true);
    let id = h.store.op(41).native_id.clone().unwrap();
    assert_eq!(h.store.state.conversations[&k].aliases, vec![id]);
}

/// §AR-ledger.3: a follow-up whose operation has lost its frozen bytes cannot
/// be done, and is passed over, so every other operation's filing still runs.
#[tokio::test]
async fn a_follow_up_with_no_frozen_bytes_is_passed_over() {
    let mut h = Harness::mail(41);
    assert_accepted(
        h.press(&send("lead-12-outreach-1", "40 sacks")).await,
        41,
        true,
    );
    assert_accepted(
        h.press(&send("lead-13-outreach-1", "12 sacks")).await,
        42,
        true,
    );
    let first = h.store.state.operations.get_mut(&OperationNumber(41));
    first.unwrap().frozen = None;
    let pending = follow_up::pending(&mut h.store).unwrap();
    let owed: Vec<_> = pending.iter().map(|p| p.follow_up.operation).collect();
    assert_eq!(owed, [OperationNumber(42)]);
}

/// §FS-sending.7: a definite failure tried again under its key is a new
/// operation in the same conversation, its own `Message-ID` joining the
/// aliases, so the id the caller stored stays good; the key then answers the
/// newest operation.
#[tokio::test]
async fn a_rejected_key_tried_again_keeps_its_conversation() {
    let mut h = Harness::mail(41);
    let lead = send("lead-12-outreach-1", "40 sacks");
    h.next_attempt(Attempt::Rejected {
        why: "connection refused before MAIL FROM".into(),
    });
    let first = answered(h.press(&lead).await);
    assert_eq!(first.outcome, Outcome::Rejected);
    assert_accepted(h.press(&lead).await, 42, true);
    let (a, b) = (h.store.op(41).clone(), h.store.op(42).clone());
    assert_eq!(a.conversation, b.conversation);
    let aliases = &h.store.state.conversations[&a.conversation].aliases;
    assert_eq!(aliases.len(), 2);
    assert_eq!(
        answered(h.press(&lead).await).conversation,
        first.conversation
    );
    assert_eq!(h.attempts(), 2);
}

/// §AR-ledger.2: two identical requests arriving together are admitted once
/// and answered twice; the second joins the attempt in flight.
#[tokio::test]
async fn two_identical_requests_are_admitted_once_and_answered_twice() {
    let mut h = Harness::mail(7);
    let k = h.store.thread_at(3);
    let request = reply(k, 3, "Thanks, confirmed.");
    let Admission::Admitted { number, .. } = h.admit(&request) else {
        panic!("not admitted");
    };
    let mut joiners = Joiners::new();
    let Admission::Join(joined) = h.admit(&request) else {
        panic!("not joined");
    };
    joiners.join(joined, "second");
    let account = h.account.clone();
    let sender = h.set.sender.as_deref_mut().unwrap();
    let first = attempt(
        &mut h.store,
        &account,
        sender,
        number,
        &h.clock,
        &mut akoe_ledger::NoKill,
    )
    .await
    .unwrap();
    assert_eq!(joiners.take(number), vec!["second"]);
    assert!(joiners.is_empty());
    let second = Answer::of(h.store.op(7), first.conversation.clone(), false).unwrap();
    assert_eq!(
        (first.outcome, second.outcome),
        (Outcome::Accepted, Outcome::Accepted)
    );
    assert_eq!(h.attempts(), 1);
}

/// §AR-ledger.3: the mark and the record each check the state they move
/// from, so neither can run twice.
#[tokio::test]
async fn the_mark_and_the_record_run_once() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(1);
    let Admission::Admitted { number, .. } = h.admit(&reply(k, 1, "Thanks")) else {
        panic!("not admitted");
    };
    let accepted = Attempt::Accepted { network_id: None };
    let account = h.account.clone();
    let now = t("2026-10-13T15:00:00Z");
    assert!(record(&mut h.store, &account, number, &accepted, now).is_err());
    mark(&mut h.store, number, now).unwrap();
    assert!(mark(&mut h.store, number, now).is_err());
    record(&mut h.store, &account, number, &accepted, now).unwrap();
    assert!(record(&mut h.store, &account, number, &accepted, now).is_err());
    assert_eq!(h.store.generation(k), Generation(2));
}
