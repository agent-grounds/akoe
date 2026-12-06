//! The keeper that has lost its lease, a turn of §FS-loop.5, against the
//! pinned ephor: a replay of an operation Akoe admitted is answered with its
//! recorded outcome, since the lookup comes before every refusal
//! (§FS-sending.5.1); anything new is refused, ephor ends that send and keeps
//! the words (§FS-sending.5.6); and the owner posts again once the source
//! vouches.

use serde_json::json;

use crate::loop_contract::reply_calls;
use crate::loop_pin;
use crate::loop_script::{self as fake, ANA, BO};
use crate::loop_world::{Options, World, said};

/// Whether `akoe status` says `wa-me` vouches.
fn vouches(w: &World) -> bool {
    let status = w.akoe_json(&["status"]);
    let accounts = status["accounts"]
        .as_array()
        .expect("status lists accounts");
    let wa = accounts.iter().find(|a| a["account"] == "wa-me").unwrap();
    wa["vouches"] == true
}

#[test]
fn a_keeper_without_its_lease_answers_a_replay_and_refuses_anything_new() {
    let Some(ephor) = loop_pin::ephor("loop_lease") else {
        return;
    };
    let options = Options {
        chat_timeout: Some(1),
        lease_seconds: 2,
        ..Options::default()
    };
    let mut w = World::with(ephor, options);
    fake::from(&w.wa, ANA, "a1", "2026-12-01T08:00:00Z", "Friday?");
    fake::from(&w.wa, BO, "b1", "2026-12-01T08:10:00Z", "Lunch?");
    w.content("Friday?");
    w.content("Lunch?");
    w.refresh_until("both chats", |w| {
        w.row(&ANA.row()).is_some() && w.row(&BO.row()).is_some()
    });

    // ephor's timeout ends the reply to Ana; Akoe records it accepted.
    fake::renew(&w.wa);
    w.eventually("the lease", || vouches(&w));
    fake::send(&w.wa, json!({"do": "hang"}));
    let out = w.reply(&ANA.row(), Some("Yes, Friday works"));
    assert!(said(&out).contains("timed out"), "{}", said(&out));
    fake::send(&w.wa, json!({"do": "release", "outcome": "accepted"}));
    w.eventually("the outcome", || {
        w.akoe(&["operation", "--account", "wa-me", "1"]).1["outcome"] == "accepted"
    });

    // No evidence on the session's connection, and the lease is lost.
    w.eventually("the lease to lapse", || !vouches(&w));
    let out = w.reply(&ANA.row(), Some("Yes, Friday works"));
    assert!(
        out.status.success(),
        "the replay is answered: {}",
        said(&out)
    );
    let answer = reply_calls(&w.forge_log()).pop().unwrap().answer;
    assert_eq!(answer, Some(json!({"status": "accepted"})));
    let note = "wa-me: cannot vouch it has seen the newest messages; nothing sent";
    let out = w.reply(&BO.row(), Some("See you at 1"));
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains(&format!("Reply not sent: {note}")),
        "{}",
        said(&out)
    );
    let answer = reply_calls(&w.forge_log()).pop().unwrap().answer;
    assert_eq!(answer, Some(json!({"status": "refused", "note": note})));
    assert_eq!(w.wa.submissions().unwrap(), 1);

    // Once the source vouches again, the owner posts again.
    fake::renew(&w.wa);
    w.eventually("the lease again", || vouches(&w));
    let out = w.reply(&BO.row(), Some("See you at 1"));
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(w.wa.submissions().unwrap(), 2);
}
