//! §FS-sending.6's five cases, each on the supplier thread at generation 3,
//! with the exact JSON ephor sends through `akoe-forge reply` and the fake
//! network's submissions counted. ephor's change E6a is played as ephor plays
//! it: a draft's saved target and a typed reply's pending intent are what it
//! sends again, never a later refresh's descriptor.

use serde_json::{Value, json};

use crate::sending::{THREAD, World, owners, supplier, supplier_thread};

fn accepted() -> Value {
    json!({"status": "accepted"})
}

/// A refresh of the supplier thread `k1`, its descriptor's generation checked.
fn refreshed(w: &World, generation: u64) -> Value {
    let target = w.target("k1");
    assert_eq!(target["generation"], generation, "{target}");
    target
}

/// The supplier writes "See you Monday", which moves the thread on.
fn supplier_writes(w: &World) {
    let o4 = "<o4@supplier.example.org>";
    let ids = [THREAD[0], THREAD[1], THREAD[2], o4];
    let monday = supplier(o4, "2026-10-07T15:00:00Z", "See you Monday");
    w.deliver(&ids, vec![monday]);
}

#[test]
fn case_a_a_lost_acknowledgement_is_answered_from_the_ledger() {
    // §FS-sending.6 (a): the saved target, generation 3, same text; 1 attempt.
    let w = World::new();
    supplier_thread(&w);
    let saved = refreshed(&w, 3);
    // Accepted as the first operation; this answer is the one ephor loses.
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), accepted());
    refreshed(&w, 4);
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), accepted());
    assert_eq!(w.submissions(), 1);
}

#[test]
fn case_b_a_repeat_typed_on_purpose_after_a_refresh_is_sent() {
    // §FS-sending.6 (b): the current target, generation 4, same text; 2 attempts.
    let w = World::new();
    supplier_thread(&w);
    let first = refreshed(&w, 3);
    assert_eq!(w.reply(&first, "Thanks"), accepted());
    // The synthetic account reads Sent, where the owner's copy is filed.
    let (_, op) = w.operation(&["1"]);
    let at = op["outcome_at"].as_str().unwrap().to_owned();
    let own = op["native_id"].as_str().unwrap().to_owned();
    assert_eq!(own, w.submitted_id(1), "the Message-ID Akoe set");
    let ids = [THREAD[0], THREAD[1], THREAD[2], own.as_str()];
    w.deliver(&ids, vec![owners(&own, &at, "Thanks")]);
    // Read back and correlated by its Message-ID, it does not count twice.
    let current = refreshed(&w, 4);
    assert_eq!(w.reply(&current, "Thanks"), accepted());
    assert_eq!(w.submissions(), 2, "as intended");
    let (code, second) = w.operation(&["2"]);
    assert_eq!(
        (code, &second["outcome"]),
        (0, &json!("accepted")),
        "{second}"
    );
}

#[test]
fn case_c_an_unknown_is_held_and_asked_again_answers_unknown() {
    // §FS-sending.6 (c): ephor holds the saved send; asked again, unknown; 1 attempt.
    let w = World::new();
    supplier_thread(&w);
    let saved = refreshed(&w, 3);
    w.script(json!({"do": "unknown", "why": "no reply after the final dot"}));
    let unknown = json!({"status": "unknown", "note":
        "mail-me: operation 1 may have reached the network; resolve it with akoe resolve"});
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), unknown);
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), unknown);
    assert_eq!(w.submissions(), 1);
}

#[test]
fn case_d_the_saved_target_is_found_before_the_stale_test() {
    // §FS-sending.6 (d): the supplier wrote (generation 5); the saved target still finds it.
    let w = World::new();
    supplier_thread(&w);
    let saved = refreshed(&w, 3);
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), accepted());
    supplier_writes(&w);
    let fresh = refreshed(&w, 5);
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), accepted());
    assert_eq!(w.submissions(), 1);
    // Without the saved target the request matches no operation: sent again.
    assert_eq!(w.reply(&fresh, "Thanks, confirmed."), accepted());
    assert_eq!(w.submissions(), 2, "why ephor saves the target");
}

#[test]
fn case_e_a_typed_reply_typed_again_sends_its_pending_intent() {
    // §FS-sending.6 (e): the pending intent's saved target, generation 3; 1 attempt.
    let w = World::new();
    supplier_thread(&w);
    let intent = refreshed(&w, 3);
    let text = "Thanks, see you Monday";
    assert_eq!(w.reply(&intent, text), accepted());
    supplier_writes(&w);
    refreshed(&w, 5);
    assert_eq!(w.reply(&intent, text), accepted());
    assert_eq!(w.submissions(), 1);
    let (code, op) = w.operation(&["1"]);
    assert_eq!((code, &op["outcome"]), (0, &json!("accepted")), "{op}");
}
