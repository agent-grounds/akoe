//! §FS-loop.5's example against the pinned ephor, on `mail-me`: the SMTP
//! server takes longer to accept than ephor's timeout, so ephor reports the
//! call failed and keeps the saved send while Akoe finishes the attempt and
//! records it `accepted`. The owner's next `p` replays the saved send, and
//! Akoe answers that acceptance from its ledger without opening an SMTP
//! session (§FS-sending.5.1). The times are scaled down: ephor's timeout is
//! the account's `timeout_seconds`, 2 where the example's is 30, and the
//! server answers the final `.` after 5 seconds where it takes 40. Pressed
//! again while the attempt still runs, `p` waits for that attempt's outcome
//! and starts no other (§FS-sending.5.1).

use std::time::{Duration, Instant};

use serde_json::json;

use akoe_testkit::smtp::{Reaction, SmtpFault, Step};

use crate::loop_contract::{Call, reply_calls};
use crate::loop_pin;
use crate::loop_world::{Options, World, said};

const ROW: &str = "mail-me:k1";
const O12: &str = "<o12@supplier.example.org>";

/// A world whose `mail-me` blocks carry ephor's `timeout` in seconds, with
/// the supplier's question fetched and the owner's answer drafted.
fn drafted(test: &str, timeout: u32) -> Option<World> {
    let options = Options {
        mail_timeout: Some(timeout),
        ..Options::default()
    };
    let mut w = World::with(loop_pin::ephor(test)?, options);
    let block = &w.proposal["sources"][0];
    assert_eq!(
        (&block["provider"], &block["timeout_seconds"]),
        (&json!("mail-me"), &json!(timeout))
    );
    w.deliver(
        O12,
        "Order 12",
        "Can you confirm order 12?",
        None,
        "2026-12-01T09:00:00Z",
    );
    w.refreshed();
    w.draft(ROW, "Thanks, confirmed.");
    Some(w)
}

/// `p` while the SMTP server takes `slow` to accept: ephor's timeout ends
/// the call first and ephor keeps the saved send. Answers the call it ended.
fn timed_out(w: &mut World, timeout: u32, slow: Duration) -> Call {
    w.peers
        .smtp
        .fault(SmtpFault::new(Step::Message, Reaction::Delay(slow)));
    let began = Instant::now();
    let out = w.reply(ROW, None);
    assert!(
        began.elapsed() < slow,
        "ephor gave up before the server answered"
    );
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let says = format!("timed out after {timeout}s");
    assert!(said(&out).contains(&says), "{}", said(&out));
    assert!(
        w.thread(ROW).get("pending_reply").is_some(),
        "ephor keeps the saved send"
    );
    let first = reply_calls(&w.forge_log()).pop().unwrap();
    assert_eq!(first.answer, None, "ephor's timeout ended akoe-forge");
    first
}

/// The second `p` was ephor's replay of `first`, answered with operation 1's
/// acceptance, and the server took one message on one session.
fn replayed(w: &World, first: &Call) {
    let calls = reply_calls(&w.forge_log());
    assert_eq!(calls.len(), 2);
    let replay = &calls[1];
    assert_eq!(replay.raw, first.raw, "the saved request, byte for byte");
    assert_eq!(replay.answer, Some(json!({"status": "accepted"})));
    assert!(w.thread(ROW).get("pending_reply").is_none());
    let (code, op) = w.akoe(&["operation", "--account", "mail-me", "1"]);
    assert_eq!((code, &op["outcome"]), (0, &json!("accepted")), "{op}");
    assert_eq!(w.akoe(&["operation", "--account", "mail-me", "2"]).0, 5);
    assert_eq!(w.peers.smtp.connections(), 1, "one SMTP session");
    assert_eq!(w.smtp_attempts(), 1, "nothing is sent twice");
}

#[test]
fn a_submission_slower_than_ephors_timeout_is_answered_from_the_ledger_at_the_replay() {
    let Some(mut w) = drafted("loop_slow", 2) else {
        return;
    };
    // `p`: the server takes 5 seconds to accept; ephor's timeout is 2.
    let first = timed_out(&mut w, 2, Duration::from_secs(5));

    // Akoe finishes the attempt and records operation 1 accepted.
    w.eventually("the acceptance", || {
        w.akoe(&["operation", "--account", "mail-me", "1"]).1["outcome"] == "accepted"
    });
    assert_eq!(w.smtp_attempts(), 1);

    // `p` again: the saved send, answered from the ledger with no session.
    let out = w.reply(ROW, None);
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("reply posted"), "{}", said(&out));
    replayed(&w, &first);
}

#[test]
fn a_replay_while_the_slow_attempt_still_runs_waits_for_its_outcome() {
    let Some(mut w) = drafted("loop_slow in flight", 3) else {
        return;
    };
    // The server answers after 4.5 seconds: past ephor's first call, and
    // within its second, made at once.
    let slow = Duration::from_millis(4500);
    let began = Instant::now();
    let first = timed_out(&mut w, 3, slow);
    let (code, op) = w.akoe(&["operation", "--account", "mail-me", "1"]);
    assert_eq!(
        (code, &op["outcome"]),
        (6, &json!(null)),
        "still in flight: {op}"
    );

    let out = w.reply(ROW, None);
    assert!(began.elapsed() >= slow, "answered once the server accepted");
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("reply posted"), "{}", said(&out));
    replayed(&w, &first);
}
