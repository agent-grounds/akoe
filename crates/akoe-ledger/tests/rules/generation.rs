//! The generation advances once per fact, in the same transaction as the fact
//! (§AR-ledger.5, §FS-sending.4).

use akoe_ledger::{Admission, Clock, mark, record};
use akoe_model::{Generation, OperationNumber, Outcome};
use akoe_net::send::Attempt;

use crate::fixtures::{Harness, answered, assert_accepted, refused, reply};
use crate::world::t;

/// §AR-ledger.5: a message advances the generation the first time Akoe
/// observes it, by its native id, and never again.
#[tokio::test]
async fn a_message_counts_once() {
    let mut h = Harness::mail(1);
    let k = h.store.mail_thread();
    let at = t("2026-10-13T10:00:00Z");
    assert_eq!(
        h.store.observe(
            k,
            "<m@supplier.example.org>",
            "orders@supplier.example.org",
            at,
            None,
            None
        ),
        Some(Generation(1))
    );
    assert_eq!(
        h.store.observe(
            k,
            "<m@supplier.example.org>",
            "orders@supplier.example.org",
            at,
            None,
            None
        ),
        None
    );
    assert_eq!(h.store.generation(k), Generation(1));
}

/// §AR-ledger.5's second example: operation 7 is accepted at generation 3 and
/// the conversation moves to 4; the refresh reads the sent copy from Sent
/// under operation 7's `Message-ID`, and the generation stays 4.
#[tokio::test]
async fn akoes_own_message_read_back_moves_nothing() {
    let mut h = Harness::mail(7);
    let k = h.store.thread_at(3);
    assert_accepted(h.press(&reply(k, 3, "Thanks, confirmed.")).await, 7, true);
    assert_eq!(h.store.generation(k), Generation(4));
    let message_id = h.store.op(7).native_id.clone().unwrap();
    let back = h.store.observe(
        k,
        message_id.as_str(),
        "owner@example.org",
        t("2026-10-13T14:05:00Z"),
        None,
        None,
    );
    assert_eq!(back, None);
    assert_eq!(h.store.generation(k), Generation(4));
}

/// §AR-ledger.5.1: Akoe's own message read back before its outcome is
/// recorded is that message's first observation and advances the generation;
/// the acceptance recorded after it advances nothing, so the message counts
/// once.
#[tokio::test]
async fn own_message_read_back_before_its_outcome_counts_once() {
    let mut h = Harness::mail(7);
    let k = h.store.thread_at(3);
    let Admission::Admitted { number, .. } = h.admit(&reply(k, 3, "Thanks, confirmed.")) else {
        panic!("not admitted");
    };
    let frozen = mark(&mut h.store, number, h.clock.now()).unwrap();
    let message_id = frozen.native_id.clone().unwrap();
    let back = h.store.observe(
        k,
        message_id.as_str(),
        "owner@example.org",
        t("2026-10-13T14:00:01Z"),
        None,
        None,
    );
    assert_eq!(back, Some(Generation(4)));
    let accepted = Attempt::Accepted { network_id: None };
    record(&mut h.store, &h.account, number, &accepted, h.clock.now()).unwrap();
    assert_eq!(h.store.generation(k), Generation(4));
    assert_eq!(h.store.op(7).advanced_to, None);
}

/// §FS-sending.4: the read-back of an operation that is `unknown` is no
/// acceptance's message, so it counts as a new message.
#[tokio::test]
async fn an_unknown_operations_message_counts_as_new() {
    let mut h = Harness::mail(10);
    let k = h.store.thread_at(3);
    h.next_unknown();
    answered(h.press(&reply(k, 3, "See you Monday")).await);
    let message_id = h.store.op(10).native_id.clone().unwrap();
    let back = h.store.observe(
        k,
        message_id.as_str(),
        "owner@example.org",
        t("2026-10-13T14:05:00Z"),
        None,
        None,
    );
    assert_eq!(back, Some(Generation(4)));
}

/// §AR-ledger.5 and §AR-store.2: a merge takes the set to one past the greater
/// generation; a draft on either row before it is stale, naming the merge, and
/// a send saved through the other row's descriptor is still found.
#[tokio::test]
async fn a_merge_goes_one_past_the_greater_and_is_named() {
    let mut h = Harness::mail(20);
    let a = h.store.thread_at(3);
    let b = h.store.thread_at(4);
    let on_b = reply(b, 4, "Confirmed");
    h.next_attempt(Attempt::Accepted { network_id: None });
    assert_accepted(h.press(&on_b).await, 20, true);
    assert_eq!(h.store.generation(b), Generation(5));
    let found = t("2026-10-14T08:00:00Z");
    assert_eq!(h.store.merge(a, b, found), Generation(6));
    assert_eq!(h.store.generation(b), Generation(6));
    assert_eq!(
        refused(h.press(&reply(a, 3, "Hello")).await),
        format!(
            "stale: found to be one thread with k{} at 2026-10-14T08:00:00Z",
            b.get()
        )
    );
    assert_accepted(h.press(&on_b).await, 20, false);
    // After the merge both rows carry the canonical descriptor.
    assert_accepted(h.press(&reply(a, 6, "Hello")).await, 21, true);
    assert_eq!(h.attempts(), 2);
}

/// §FS-sending.4's first example: a reply accepted moves the generation, and a
/// draft made before it is refused naming that reply's words.
#[tokio::test]
async fn an_accepted_reply_stales_the_drafts_before_it() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(1);
    assert_accepted(
        h.press(&reply(k, 1, "Can you deliver by Friday?")).await,
        1,
        true,
    );
    assert_eq!(
        refused(h.press(&reply(k, 1, "I accept €100")).await),
        "stale: operation 1 was accepted: \"Can you deliver by Friday?\""
    );
    // §FS-sending.5.5: typed again, the words carry the current generation.
    assert_accepted(h.press(&reply(k, 2, "I accept €100")).await, 2, true);
}

/// §AR-ledger.2.1 "Stale across a merge" and §AR-store.2 (reading 2026-12-06):
/// two rows at generation 3 count apart, so after a merge a replay of a reply
/// saved on `A` finds `A`'s operation and never `B`'s with the same words.
/// `A`'s is `unknown`, so the replay is answered `unknown`, naming it, and
/// never with `B`'s acceptance.
#[tokio::test]
async fn a_replay_across_a_merge_finds_its_own_rows_unknown() {
    let mut h = Harness::mail(7);
    let a = h.store.thread_at(3);
    let b = h.store.thread_at(3);
    h.next_unknown();
    let unknown = answered(h.press(&reply(a, 3, "Thanks!")).await);
    assert_eq!(unknown.outcome, Outcome::Unknown);
    h.next_attempt(Attempt::Accepted { network_id: None });
    assert_accepted(h.press(&reply(b, 3, "Thanks!")).await, 8, true);
    assert_eq!(
        h.store.merge(a, b, t("2026-10-14T08:00:00Z")),
        Generation(5)
    );

    let replay = answered(h.press(&reply(a, 3, "Thanks!")).await);
    assert_eq!(replay.operation, Some(OperationNumber(7)), "{replay:?}");
    assert_eq!(replay.outcome, Outcome::Unknown);
    assert!(!replay.attempted_now);
    assert_accepted(h.press(&reply(b, 3, "Thanks!")).await, 8, false);
    assert_eq!(h.attempts(), 2);
}

/// The mirror of the case above: `A`'s operation was accepted and `B`'s with
/// the same words rejected. After the merge `A`'s replay is answered with its
/// own acceptance, never refused as stale naming it; `B`'s, found rejected,
/// goes on as new and is stale, naming the merge (§AR-ledger.2.1).
#[tokio::test]
async fn a_replay_across_a_merge_finds_its_own_rows_acceptance() {
    let mut h = Harness::mail(7);
    let a = h.store.thread_at(3);
    let b = h.store.thread_at(3);
    h.next_attempt(Attempt::Accepted { network_id: None });
    assert_accepted(h.press(&reply(a, 3, "Thanks!")).await, 7, true);
    h.next_attempt(Attempt::Rejected {
        why: "550 mailbox full".into(),
    });
    assert_eq!(
        answered(h.press(&reply(b, 3, "Thanks!")).await).outcome,
        Outcome::Rejected
    );
    assert_eq!(
        h.store.merge(a, b, t("2026-10-14T08:00:00Z")),
        Generation(5)
    );

    assert_accepted(h.press(&reply(a, 3, "Thanks!")).await, 7, false);
    let stale = refused(h.press(&reply(b, 3, "Thanks!")).await);
    assert!(
        stale.starts_with("stale: found to be one thread with "),
        "{stale}"
    );
    assert_eq!(h.attempts(), 2);
}

/// §AR-store.2: from the merge's generation on the two rows count as one, so
/// a reply admitted through one row's descriptor is found through the other's.
#[tokio::test]
async fn from_the_merge_on_either_key_finds_the_operation() {
    let mut h = Harness::mail(7);
    let a = h.store.thread_at(3);
    let b = h.store.thread_at(3);
    assert_eq!(
        h.store.merge(a, b, t("2026-10-14T08:00:00Z")),
        Generation(4)
    );
    h.next_attempt(Attempt::Accepted { network_id: None });
    assert_accepted(h.press(&reply(a, 4, "Thanks!")).await, 7, true);
    assert_accepted(h.press(&reply(b, 4, "Thanks!")).await, 7, false);
    assert_eq!(h.attempts(), 1);
}
