//! §FS-loop.5's example against the pinned ephor, on `mail-me`: the SMTP
//! server takes longer to accept than ephor's timeout, so ephor reports the
//! call failed and keeps the saved send while Akoe finishes the attempt and
//! records it `accepted`. The owner's next `p` replays the saved send, and
//! Akoe answers that acceptance from its ledger without opening an SMTP
//! session (§FS-sending.5.1). The times are scaled down: ephor's timeout is
//! the account's `timeout_seconds`, 2 where the example's is 30, and the
//! server answers the final `.` after 5 seconds where it takes 40.

use std::time::{Duration, Instant};

use serde_json::json;

use akoe_testkit::smtp::{Reaction, SmtpFault, Step};

use crate::loop_contract::reply_calls;
use crate::loop_pin;
use crate::loop_world::{Options, World, said};

const ROW: &str = "mail-me:k1";
const O12: &str = "<o12@supplier.example.org>";
/// ephor's timeout on `mail-me`, in seconds.
const TIMEOUT: u32 = 2;
/// How long the SMTP server takes to accept the message.
const SLOW: Duration = Duration::from_secs(5);

#[test]
fn a_submission_slower_than_ephors_timeout_is_answered_from_the_ledger_at_the_replay() {
    let Some(ephor) = loop_pin::ephor("loop_slow") else {
        return;
    };
    let options = Options {
        mail_timeout: Some(TIMEOUT),
        ..Options::default()
    };
    let mut w = World::with(ephor, options);
    let block = &w.proposal["sources"][0];
    assert_eq!(
        (&block["provider"], &block["timeout_seconds"]),
        (&json!("mail-me"), &json!(TIMEOUT))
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

    // `p`: the server takes 5 seconds to accept; ephor's timeout is 2.
    w.peers
        .smtp
        .fault(SmtpFault::new(Step::Message, Reaction::Delay(SLOW)));
    let began = Instant::now();
    let out = w.reply(ROW, None);
    assert!(
        began.elapsed() < SLOW,
        "ephor gave up before the server answered"
    );
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let timed_out = format!("timed out after {TIMEOUT}s");
    assert!(said(&out).contains(&timed_out), "{}", said(&out));
    assert!(
        w.thread(ROW).get("pending_reply").is_some(),
        "ephor keeps the saved send"
    );
    let first = reply_calls(&w.forge_log()).pop().unwrap();
    assert_eq!(first.answer, None, "ephor's timeout ended akoe-forge");

    // Akoe finishes the attempt and records operation 1 accepted.
    w.eventually("the acceptance", || {
        w.akoe(&["operation", "--account", "mail-me", "1"]).1["outcome"] == "accepted"
    });
    assert_eq!(w.smtp_attempts(), 1);
    let sessions = w.peers.smtp.connections();

    // `p` again: the saved send, answered from the ledger with no session.
    let out = w.reply(ROW, None);
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("reply posted"), "{}", said(&out));
    let calls = reply_calls(&w.forge_log());
    assert_eq!(calls.len(), 2);
    let replay = &calls[1];
    assert_eq!(replay.raw, first.raw, "the saved request, byte for byte");
    assert_eq!(replay.answer, Some(json!({"status": "accepted"})));
    assert_eq!(
        w.peers.smtp.connections(),
        sessions,
        "no SMTP session opened"
    );
    assert!(w.thread(ROW).get("pending_reply").is_none());
    assert_eq!(w.smtp_attempts(), 1, "nothing is sent twice");
}
