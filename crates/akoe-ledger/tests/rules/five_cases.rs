//! The five cases of §FS-sending.6, one test per row, and §AR-testing.2's
//! example: a supplier thread at generation 3, and how many attempts each
//! case makes.

use akoe_model::{Generation, Outcome};

use crate::fixtures::{Harness, answered, assert_accepted, refused, reply};
use crate::world::t;

/// Row (a) of §FS-sending.6: "Thanks, confirmed." is accepted as operation 7
/// and the generation becomes 4; the acknowledgement is lost and the saved
/// target, generation 3, is pressed again: operation 7's acceptance, 1 attempt.
#[tokio::test]
async fn case_a_a_lost_acknowledgement_is_answered_by_the_acceptance() {
    let mut h = Harness::mail(7);
    let k = h.store.thread_at(3);
    let saved = reply(k, 3, "Thanks, confirmed.");
    assert_accepted(h.press(&saved).await, 7, true);
    assert_eq!(h.store.generation(k), Generation(4));
    assert_accepted(h.press(&saved).await, 7, false);
    assert_eq!(h.attempts(), 1);
}

/// Row (b) of §FS-sending.6: "Thanks" accepted as operation 8 at 14:02; after a
/// refresh, typed again on purpose with the current target, generation 4:
/// operation 9 is admitted and sent, 2 attempts as intended.
#[tokio::test]
async fn case_b_a_deliberate_repeat_on_the_current_target_sends_again() {
    let mut h = Harness::mail(8);
    let k = h.store.thread_at(3);
    assert_accepted(h.press(&reply(k, 3, "Thanks")).await, 8, true);
    assert_accepted(h.press(&reply(k, 4, "Thanks")).await, 9, true);
    assert_eq!(h.attempts(), 2);
    // A repeat that still carried generation 3 would be answered as case (a).
    assert_accepted(h.press(&reply(k, 3, "Thanks")).await, 8, false);
    assert_eq!(h.attempts(), 2);
}

/// Row (c) of §FS-sending.6: `p` admits operation 10, which ends `unknown`;
/// ephor holds the saved send, and asked again Akoe answers operation 10's
/// `unknown`: 1 attempt.
#[tokio::test]
async fn case_c_an_unknown_is_answered_unknown_and_never_attempted_again() {
    let mut h = Harness::mail(10);
    let k = h.store.thread_at(3);
    let saved = reply(k, 3, "Thanks, confirmed.");
    h.next_unknown();
    let first = answered(h.press(&saved).await);
    assert_eq!(first.outcome, Outcome::Unknown);
    let again = answered(h.press(&saved).await);
    assert_eq!(again.outcome, Outcome::Unknown);
    assert!(!again.attempted_now);
    let note = again.note.map(|n| match n {
        akoe_ledger::Note::Unknown(u) => u.to_string(),
        other => panic!("{other:?}"),
    });
    assert_eq!(
        note.as_deref(),
        Some("operation 10 may have reached the network; resolve it with akoe resolve")
    );
    assert_eq!(h.attempts(), 1);
}

/// Row (d) of §FS-sending.6: as (a), but the supplier writes "See you Monday"
/// (generation 5) before the second press; the saved generation-3 target finds
/// operation 7 before the stale test: 1 attempt. This is also §AR-testing.2's
/// example, and §AR-ledger.2's example of case (d).
#[tokio::test]
async fn case_d_the_lookup_comes_before_the_stale_test() {
    let mut h = Harness::mail(7);
    let k = h.store.thread_at(3);
    let saved = reply(k, 3, "Thanks, confirmed.");
    assert_accepted(h.press(&saved).await, 7, true);
    h.store.observe_at(
        k,
        "<monday@supplier.example.org>",
        t("2026-10-13T15:00:00Z"),
    );
    assert_eq!(h.store.generation(k), Generation(5));
    assert_accepted(h.press(&saved).await, 7, false);
    assert_eq!(h.attempts(), 1);
    // Without the saved target, generation 5's descriptor matches nothing and
    // other words at generation 3 are refused as stale.
    let other = refused(h.press(&reply(k, 3, "Thanks")).await);
    assert!(other.starts_with("stale: "), "{other}");
}

/// Row (e) of §FS-sending.6: "Thanks, see you Monday" is accepted as operation
/// 11 and its acknowledgement lost; the supplier writes; the same command
/// again carries the pending intent's saved target, generation 3: operation
/// 11's acceptance, 1 attempt.
#[tokio::test]
async fn case_e_a_typed_reply_replayed_from_its_pending_intent() {
    let mut h = Harness::mail(11);
    let k = h.store.thread_at(3);
    let intent = reply(k, 3, "Thanks, see you Monday");
    assert_accepted(h.press(&intent).await, 11, true);
    h.store
        .observe_at(k, "<later@supplier.example.org>", t("2026-10-13T16:00:00Z"));
    assert_accepted(h.press(&intent).await, 11, false);
    assert_eq!(h.attempts(), 1);
}

/// §AR-testing.2's first example, as written: admitted at generation 3 and
/// accepted, then the same request at generation 3 after the conversation
/// reached 5; the fake adapter saw one `attempt`.
#[tokio::test]
async fn one_attempt_seen_after_the_conversation_moved_on() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(3);
    let request = reply(k, 3, "Thanks, confirmed.");
    assert_accepted(h.press(&request).await, 1, true);
    h.store
        .observe_at(k, "<five@supplier.example.org>", t("2026-10-14T09:00:00Z"));
    assert_eq!(h.store.generation(k), Generation(5));
    assert_accepted(h.press(&request).await, 1, false);
    assert_eq!(h.net.submissions().len(), 1);
}
