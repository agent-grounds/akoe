//! ephor kills a slow `akoe-forge` at its timeout; the attempt is `akoed`'s
//! and finishes, its outcome is recorded, and ephor's replay later reads it
//! without a second submission (§FS-sending.5.1, §FS-sending.2). The fake
//! network holds the submission as a slow SMTP server would, until the test
//! lets it answer.

use std::process::Child;

use serde_json::json;

use crate::sending::{World, eventually, supplier_thread};

/// Kills `forge` as ephor does at its timeout, and reaps it.
fn kill(mut forge: Child) {
    forge.kill().unwrap();
    let status = forge.wait().unwrap();
    assert!(!status.success(), "it was killed, so it answered nothing");
}

#[test]
fn a_killed_client_ends_only_its_wait_and_the_replay_reads_the_outcome() {
    // The example of §FS-sending.5.1's lookup: accepted at second 40, ephor's timeout 30.
    let w = World::new();
    supplier_thread(&w);
    let saved = w.target("k1");
    w.script(json!({"do": "hang"}));
    let forge = w.spawn_reply(&saved, "Thanks, confirmed.");
    eventually("the submission", || w.submissions() == 1);
    kill(forge);
    let (code, op) = w.operation(&["1"]);
    assert_eq!(
        (code, &op["outcome"]),
        (6, &json!(null)),
        "still attempting: {op}"
    );
    w.script(json!({"do": "release", "outcome": "accepted"}));
    eventually("the recorded acceptance", || w.operation(&["1"]).0 == 0);
    // The owner presses `p` again; ephor replays the saved request.
    assert_eq!(
        w.reply(&saved, "Thanks, confirmed."),
        json!({"status": "accepted"})
    );
    assert_eq!(w.submissions(), 1, "no session opened for the replay");
}

#[test]
fn a_replay_while_the_attempt_runs_waits_for_its_outcome_and_starts_none() {
    // §FS-sending.5.1: a request identical to one still being attempted waits for it.
    let w = World::new();
    supplier_thread(&w);
    let saved = w.target("k1");
    w.script(json!({"do": "hang"}));
    kill({
        let forge = w.spawn_reply(&saved, "Thanks, confirmed.");
        eventually("the submission", || w.submissions() == 1);
        forge
    });
    let mut replay = w.spawn_reply(&saved, "Thanks, confirmed.");
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(
        replay.try_wait().unwrap().is_none(),
        "it waits on the attempt"
    );
    w.script(json!({"do": "release", "outcome": "unknown"}));
    let out = replay.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let unknown = json!({"status": "unknown", "note":
        "mail-me: operation 1 may have reached the network; resolve it with akoe resolve"});
    assert_eq!(w.typed(&out), unknown);
    assert_eq!(w.submissions(), 1);
}
