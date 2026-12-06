//! §FS-sending.6's five cases against the pinned ephor, on `mail-me`: the
//! real mail adapter on the test IMAP and SMTP servers over TLS, and the
//! supplier thread at generation 3. Every send is ephor's own: a draft is
//! dispatched as ephor dispatches one and posted with `p`, a typed reply is
//! `ephor reply` with words, and every repeat is ephor's replay of what it
//! saved before it called Akoe (ephor's change E6a), a draft's original
//! target or a typed reply's pending intent, never the latest refresh's
//! descriptor. An acknowledgement is lost as the world loses one: Akoe
//! answers, and ephor reads a failed call. Each case counts the submissions
//! in the SMTP server's command log.

use serde_json::{Value, json};

use akoe_testkit::smtp::{Reaction, SmtpFault, Step};

use crate::loop_contract::{Call, reply_calls};
use crate::loop_pin;
use crate::loop_world::{World, from_now, said};

const ROW: &str = "mail-me:k1";
const O1: &str = "<o1@supplier.example.org>";
const O2: &str = "<o2@example.org>";
const O3: &str = "<o3@supplier.example.org>";
const O4: &str = "<o4@supplier.example.org>";

fn accepted() -> Value {
    json!({"status": "accepted"})
}

/// The supplier thread at generation 3, as ephor's feed shows it: the
/// supplier's order, the owner's question sent from another client and filed
/// in Sent, and the supplier's answer.
fn supplier_thread(test: &str) -> Option<World> {
    let mut w = World::new(loop_pin::ephor(test)?);
    w.deliver(
        O1,
        "Order 12",
        "Order 12: ten crates.",
        None,
        "2026-12-01T09:14:00Z",
    );
    w.file_sent(
        O2,
        "Re: Order 12",
        "Can you do Thursday?",
        O1,
        "2026-12-01T10:02:00Z",
    );
    w.deliver(
        O3,
        "Re: Order 12",
        "Thursday works. Confirm?",
        Some(O2),
        "2026-12-01T11:30:00Z",
    );
    w.refreshed();
    assert_eq!(descriptor(&w)["generation"], 3, "{}", w.listed(ROW));
    Some(w)
}

/// The reply descriptor ephor's feed shows on the thread now.
fn descriptor(w: &World) -> Value {
    w.listed(ROW)["raw"]["threads"][0]["reply"].clone()
}

/// The supplier writes again on the thread, after the owner's reply was
/// accepted, which moves it on.
fn supplier_writes(w: &mut World, words: &str) {
    w.deliver(O4, "Re: Order 12", words, Some(O3), &from_now(5));
}

/// The thread ends with the owner's accepted `reply`, placed by its `Date`,
/// then the supplier's `later` mail, so the row still waits on the reader.
fn answered_then_written(w: &World, reply: &str, later: &str) {
    let row = w.listed(ROW);
    let messages = row["raw"]["threads"][0]["messages"].as_array().unwrap();
    let tail: Vec<(bool, &str)> = messages[messages.len() - 2..]
        .iter()
        .map(|m| (m["mine"] == true, m["text"].as_str().unwrap()))
        .collect();
    let later = format!("{later}\r\n");
    assert_eq!(tail, [(true, reply), (false, later.as_str())], "{row}");
    assert_eq!(
        row["needs_response"], true,
        "the supplier wrote last: {row}"
    );
}

/// The last `akoe-forge reply` ephor ran.
fn last_reply(w: &World) -> Call {
    reply_calls(&w.forge_log())
        .pop()
        .expect("ephor ran akoe-forge reply")
}

/// Whether ephor still holds a saved send on the row.
fn holds(w: &World) -> bool {
    w.thread(ROW).get("pending_reply").is_some()
}

/// The outcome Akoe's ledger records for operation `n`, with the exit code.
fn operation(w: &World, n: u64) -> (i32, Value) {
    let (code, op) = w.akoe(&["operation", "--account", "mail-me", &n.to_string()]);
    (code, op["outcome"].clone())
}

/// Posts on the row, typed `words` or the draft, and loses the
/// acknowledgement: Akoe accepts, ephor reads a failed call and keeps its
/// saved send. Answers the call ephor lost.
fn posted_and_lost(w: &mut World, words: Option<&str>, saved: &Value) -> Call {
    w.lose_next_acknowledgement();
    let out = w.reply(ROW, words);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(!said(&out).contains("reply posted"), "{}", said(&out));
    let lost = last_reply(w);
    assert!(lost.lost, "the answer never reached ephor");
    assert_eq!(lost.answer, Some(accepted()), "Akoe accepted it");
    assert_eq!(&lost.request["target"], saved);
    assert!(holds(w), "ephor keeps the saved send");
    assert_eq!(operation(w, 1), (0, json!("accepted")));
    assert_eq!(w.smtp_attempts(), 1);
    lost
}

/// The replay ephor sent: the saved request byte for byte, answered with
/// operation 1's acceptance, and nothing held after it. It admitted nothing:
/// the next refresh shows the thread at the generation it had, and Akoe filed
/// one copy in Sent (§FS-sending.11).
fn replayed(w: &World, lost: &Call) -> Call {
    let replay = last_reply(w);
    assert!(!replay.lost);
    assert_eq!(replay.raw, lost.raw, "the saved request, byte for byte");
    assert_eq!(replay.request["target"]["generation"], 3);
    assert_eq!(replay.answer, Some(accepted()));
    assert!(!holds(w), "the saved send is confirmed");
    assert_eq!(operation(w, 2).0, 5, "no second operation was admitted");
    let generation = descriptor(w)["generation"].clone();
    w.refreshed();
    assert_eq!(descriptor(w)["generation"], generation, "nothing moved");
    filed(w, 1);
    replay
}

/// Akoe filed `n` copies in Sent, one for each accepted operation.
fn filed(w: &World, n: usize) {
    let appends = || w.peers.imap.log().count("APPEND");
    w.eventually("the Sent copies", || appends() >= n);
    assert_eq!(appends(), n, "{:?}", w.peers.imap.log().starting("APPEND"));
}

#[test]
fn case_a_a_lost_acknowledgement_is_answered_from_the_ledger_and_the_draft_retired() {
    // §FS-sending.6 (a): the saved target, generation 3, same text; 1 attempt.
    let Some(mut w) = supplier_thread("loop_five_cases a") else {
        return;
    };
    let draft = w.draft(ROW, "Thanks, confirmed.");
    let saved = descriptor(&w);
    let lost = posted_and_lost(&mut w, None, &saved);
    assert_eq!(lost.request["text"], "Thanks, confirmed.");

    // The owner refreshes: Akoe's acceptance moved the thread to generation 4,
    // and its copy in Sent, read back as operation 1's, moves it no further.
    filed(&w, 1);
    w.refreshed();
    let op = w.akoe(&["operation", "--account", "mail-me", "1"]).1;
    assert_eq!(op["evidence"], json!([op["native_id"]]), "read back: {op}");
    assert_eq!(descriptor(&w)["generation"], 4);

    // `p` again: ephor sends the saved target, and retires the draft.
    let out = w.reply(ROW, None);
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("reply posted"), "{}", said(&out));
    replayed(&w, &lost);
    assert!(!draft.exists(), "the draft is retired");
    assert!(
        draft
            .with_file_name(format!(
                "{}.posted.md",
                draft.file_stem().unwrap().to_string_lossy()
            ))
            .exists(),
        "kept beside it, marked posted"
    );
    // A third `p` finds no draft to post, and asks Akoe nothing.
    let calls = reply_calls(&w.forge_log()).len();
    let out = w.reply(ROW, None);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert_eq!(reply_calls(&w.forge_log()).len(), calls, "{}", said(&out));
    assert_eq!(w.smtp_attempts(), 1);
}

#[test]
fn case_b_a_repeat_typed_on_purpose_after_a_refresh_is_sent() {
    // §FS-sending.6 (b): the current target, generation 4, same text; 2 attempts.
    let Some(mut w) = supplier_thread("loop_five_cases b") else {
        return;
    };
    let out = w.reply(ROW, Some("Thanks"));
    assert!(out.status.success(), "{}", said(&out));
    let first = last_reply(&w);
    assert_eq!(first.request["target"]["generation"], 3);
    assert_eq!(first.answer, Some(accepted()));
    assert_eq!(w.smtp_attempts(), 1);

    // Before a refresh, ephor refuses the repeat itself and asks for one.
    let calls = reply_calls(&w.forge_log()).len();
    let out = w.reply(ROW, Some("Thanks"));
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let repeat =
        "The confirmed reply descriptor is unchanged; refresh before an intentional repeat";
    assert!(said(&out).contains(repeat), "{}", said(&out));
    assert_eq!(
        reply_calls(&w.forge_log()).len(),
        calls,
        "Akoe is not asked"
    );

    // After it, the typed repeat takes the current target and is sent. The
    // Sent copy of the first, read back as operation 1's, does not move it on.
    filed(&w, 1);
    w.refreshed();
    let current = descriptor(&w);
    assert_eq!(current["generation"], 4);
    let out = w.reply(ROW, Some("Thanks"));
    assert!(out.status.success(), "{}", said(&out));
    let second = last_reply(&w);
    assert_eq!(second.request["target"], current);
    assert_eq!(second.request["text"], "Thanks");
    assert_eq!(second.answer, Some(accepted()));
    assert_eq!(operation(&w, 2), (0, json!("accepted")));
    filed(&w, 2);
    assert_eq!(w.smtp_attempts(), 2, "as intended");
}

#[test]
fn case_c_an_unknown_is_held_and_ephor_sends_nothing_again() {
    // §FS-sending.6 (c): ephor holds the saved send; asked again, unknown; 1 attempt.
    let Some(mut w) = supplier_thread("loop_five_cases c") else {
        return;
    };
    w.peers
        .smtp
        .fault(SmtpFault::new(Step::Message, Reaction::Drop));
    w.draft(ROW, "Thanks, confirmed.");
    let out = w.reply(ROW, None);
    let note = "mail-me: operation 1 may have reached the network; resolve it with akoe resolve";
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(said(&out).contains(note), "{}", said(&out));
    let first = last_reply(&w);
    let unknown = json!({"status": "unknown", "note": note});
    assert_eq!(first.answer, Some(unknown.clone()));
    assert!(holds(&w));
    assert_eq!(w.smtp_attempts(), 1);

    // `p` again: ephor sends nothing until a person resolves it.
    let calls = reply_calls(&w.forge_log()).len();
    let out = w.reply(ROW, None);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains("Reply outcome is held"),
        "{}",
        said(&out)
    );
    assert_eq!(reply_calls(&w.forge_log()).len(), calls, "nothing sent");
    assert!(holds(&w));

    // Asked again with the same bytes, Akoe answers operation 1's unknown.
    let again = w.d.forge(&["reply"], &first.raw).expect("akoe-forge runs");
    let answer: Value = serde_json::from_slice(&again.stdout).unwrap();
    assert_eq!(answer, unknown);
    assert_eq!(operation(&w, 1), (6, json!("unknown")));
    assert_eq!(w.peers.imap.log().count("APPEND"), 0, "nothing is filed");
    assert_eq!(w.smtp_attempts(), 1);
}

#[test]
fn case_d_the_saved_target_is_found_before_the_stale_test() {
    // §FS-sending.6 (d): the supplier wrote (generation 5); the saved target finds it.
    let Some(mut w) = supplier_thread("loop_five_cases d") else {
        return;
    };
    w.draft(ROW, "Thanks, confirmed.");
    let saved = descriptor(&w);
    let lost = posted_and_lost(&mut w, None, &saved);

    // The supplier writes "See you Monday" and the feed refreshes.
    supplier_writes(&mut w, "See you Monday");
    w.refreshed();
    let fresh = descriptor(&w);
    assert_eq!(fresh["generation"], 5);
    assert!(holds(&w), "a refresh never replaces the saved target");

    // `p` again: the saved target, generation 3, finds operation 1.
    let out = w.reply(ROW, None);
    assert!(out.status.success(), "{}", said(&out));
    let replay = replayed(&w, &lost);
    assert_ne!(replay.request["target"], fresh);
    answered_then_written(&w, "Thanks, confirmed.", "See you Monday");
    assert_eq!(w.smtp_attempts(), 1);
}

#[test]
fn case_e_a_typed_reply_typed_again_sends_its_pending_intent() {
    // §FS-sending.6 (e): the pending intent's saved target, generation 3; 1 attempt.
    let Some(mut w) = supplier_thread("loop_five_cases e") else {
        return;
    };
    let text = "Thanks, see you Monday";
    let saved = descriptor(&w);
    let lost = posted_and_lost(&mut w, Some(text), &saved);
    assert_eq!(lost.request["text"], text);

    // The supplier writes, and the feed refreshes past the saved target.
    supplier_writes(&mut w, "Monday it is.");
    w.refreshed();
    assert_eq!(descriptor(&w)["generation"], 5);

    // The owner types the same command again: the pending intent goes.
    let out = w.reply(ROW, Some(text));
    assert!(out.status.success(), "{}", said(&out));
    replayed(&w, &lost);
    answered_then_written(&w, text, "Monday it is.");
    assert_eq!(w.smtp_attempts(), 1);
}
