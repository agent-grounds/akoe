//! The turns of §FS-loop.5 a send can take, against the pinned ephor: ephor's
//! timeout ending `akoe-forge` mid-attempt, and the block changed before the
//! saved send is recovered; a draft gone stale by a message ephor fetched,
//! which ephor refuses without asking Akoe; one gone stale by a message only
//! Akoe saw, which Akoe refuses (§FS-sending.5.3); and a message the network
//! refuses. ephor ends a refused send and keeps the draft (§FS-privacy.5.5).

use serde_json::json;

use akoe_testkit::smtp::{Reaction, SmtpFault, Step};

use crate::loop_contract::reply_calls;
use crate::loop_pin;
use crate::loop_script as fake;
use crate::loop_world::{ANA, Options, World, said};

const ROW: &str = "mail-me:k1";
const O12: &str = "<o12@supplier.example.org>";

/// A mail world whose supplier asked about order 12, refreshed once.
fn asked(test: &str) -> Option<World> {
    let mut w = World::new(loop_pin::ephor(test)?);
    w.deliver(
        O12,
        "Order 12",
        "€100 a crate?",
        None,
        "2026-12-01T09:00:00Z",
    );
    w.refreshed();
    Some(w)
}

/// The supplier's next mail on the thread, saying `text`.
fn again(w: &mut World, text: &str) {
    w.deliver(
        "<o13@supplier.example.org>",
        "Re: Order 12",
        text,
        Some(O12),
        "2026-12-01T10:00:00Z",
    );
}

/// The draft ephor shows on `row`, and whether it holds a send.
fn kept(w: &World, row: &str) -> (serde_json::Value, bool) {
    let t = w.thread(row);
    (t["draft"]["text"].clone(), t.get("pending_reply").is_some())
}

#[test]
fn a_send_ephors_timeout_ended_is_answered_from_the_ledger_once_its_block_is_back() {
    let Some(ephor) = loop_pin::ephor("loop_turns timeout") else {
        return;
    };
    let options = Options {
        chat_timeout: Some(1),
        ..Options::default()
    };
    let mut w = World::with(ephor, options);
    let row = format!("wa-me-direct:{ANA}~1");
    fake::from_ana(&w.wa, "m1", "2026-12-01T08:00:00Z", "Friday?");
    w.content("Friday?");
    w.refresh_until("Ana's message", |w| w.row(&row).is_some());

    // ephor's timeout ends akoe-forge while the attempt hangs.
    fake::send(&w.wa, json!({"do": "hang"}));
    let out = w.reply(&row, Some("Yes, Friday works"));
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(said(&out).contains("timed out after 1s"), "{}", said(&out));
    // Akoe finishes the attempt and records its outcome.
    fake::send(&w.wa, json!({"do": "release", "outcome": "accepted"}));
    w.eventually("the outcome", || {
        w.akoe(&["operation", "--account", "wa-me", "1"]).1["outcome"] == "accepted"
    });

    // A changed block: ephor refuses to recover the send, and Akoe is not called.
    let pasted = w.status();
    let mut changed = pasted.clone();
    changed["sources"][1]["timeout_seconds"] = json!(5);
    assert_eq!(changed["sources"][1]["provider"], "wa-me-direct");
    w.configure(changed);
    let calls = reply_calls(&w.forge_log()).len();
    let out = w.reply(&row, Some("Yes, Friday works"));
    assert!(!out.status.success(), "{}", said(&out));
    assert_eq!(
        reply_calls(&w.forge_log()).len(),
        calls,
        "Akoe was not called"
    );

    // Put back as printed, `p` again gets the recorded outcome; nothing goes twice.
    w.configure(pasted);
    let out = w.reply(&row, Some("Yes, Friday works"));
    assert!(out.status.success(), "{}", said(&out));
    let last = reply_calls(&w.forge_log()).pop().unwrap();
    assert_eq!(last.answer, Some(json!({"status": "accepted"})));
    assert_eq!(w.wa.submissions().unwrap(), 1);
}

#[test]
fn a_draft_gone_stale_by_a_message_ephor_fetched_is_refused_by_ephor_alone() {
    let Some(mut w) = asked("loop_turns fetched") else {
        return;
    };
    w.draft(ROW, "Yes, €100 works.");
    again(&mut w, "It is €150 now.");
    w.refreshed();
    let out = w.reply(ROW, None);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(said(&out).contains("stale"), "{}", said(&out));
    assert!(reply_calls(&w.forge_log()).is_empty(), "Akoe is not called");
    assert_eq!(w.submissions(), 0);
    assert_eq!(kept(&w, ROW).0, "Yes, €100 works.");
}

#[test]
fn a_draft_gone_stale_by_a_message_only_akoe_saw_is_ended_and_kept() {
    let Some(mut w) = asked("loop_turns akoe saw") else {
        return;
    };
    w.draft(ROW, "Ten crates at €100.");
    // A program's `akoe wait` reads the new mail; ephor has not fetched it.
    let first = w.akoe(&["wait", "--account", "mail-me", "--after", ""]).1;
    let cursor = first["cursor"]
        .as_str()
        .expect("wait prints a cursor")
        .to_owned();
    again(&mut w, "€1,000");
    let (code, moved) = w.akoe(&["wait", "--account", "mail-me", "--after", &cursor]);
    assert_eq!(code, 0, "{moved}");
    let note = format!(
        "mail-me: stale: newer message from {}: \"€1,000\"; nothing sent",
        crate::loop_world::SUPPLIER
    );
    let out = w.reply(ROW, None);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains(&format!("Reply not sent: {note}")),
        "{}",
        said(&out)
    );
    let answer = reply_calls(&w.forge_log()).pop().unwrap().answer;
    assert_eq!(answer, Some(json!({"status": "refused", "note": note})));
    assert_eq!(w.submissions(), 0);
    assert_eq!(kept(&w, ROW), (json!("Ten crates at €100."), false));
}

#[test]
fn a_message_the_network_refuses_is_ended_and_the_draft_kept() {
    let Some(mut w) = asked("loop_turns rejected") else {
        return;
    };
    w.peers.smtp.fault(SmtpFault::new(
        Step::Rcpt,
        Reaction::Reply(550, "5.1.1 no such mailbox".into()),
    ));
    w.draft(ROW, "Ten crates, please.");
    let out = w.reply(ROW, None);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let note = "mail-me: operation 1 was rejected by the network: the SMTP server refused a \
                recipient; nothing sent";
    assert!(
        said(&out).contains(&format!("Reply not sent: {note}")),
        "{}",
        said(&out)
    );
    let answer = reply_calls(&w.forge_log()).pop().unwrap().answer;
    assert_eq!(answer, Some(json!({"status": "refused", "note": note})));
    let (code, op) = w.akoe(&["operation", "--account", "mail-me", "1"]);
    assert_eq!((code, &op["outcome"]), (3, &json!("rejected")), "{op}");
    assert_eq!(kept(&w, ROW), (json!("Ten crates, please."), false));
    // A definite failure may be tried again: the kept draft posts.
    let out = w.reply(ROW, None);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(w.submissions(), 1);
}
