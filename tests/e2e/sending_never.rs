//! Every bullet of §FS-sending.9 end to end: what Akoe never does when sending,
//! each shown by what the fake network received and what `akoe-forge` and
//! `akoe` answered.

use std::time::Duration;

use serde_json::json;

use crate::sending::{MAIL_ME, THREAD, World, account, eventually, supplier, supplier_thread};

/// crop-warden's `akoe send` of `body` under `key` to the supplier.
fn send(w: &World, key: &str, to: &[&str], body: &str) -> (i32, serde_json::Value, String) {
    let file = w.body_file(&format!("{key}.txt"), body.as_bytes());
    let mut args = vec!["send", "--account", MAIL_ME, "--as", "crop-warden"];
    args.extend([
        "--key",
        key,
        "--subject",
        "Seed potatoes",
        "--body-file",
        &file,
    ]);
    for t in to {
        args.extend(["--to", t]);
    }
    w.akoe(&args)
}

#[test]
fn it_never_makes_a_second_attempt_for_an_operation() {
    // §FS-sending.9, §FS-sending.2: one found in flight after a kill is unknown, never retried.
    for (point, reached) in [("after-mark", 0), ("after-submit", 1)] {
        let mut w = World::with(&account(""), &[("AKOE_KILL_AT", point)]);
        supplier_thread(&w);
        let saved = w.target("k1");
        let out = w.forge_reply(&w.reply_request(&saved, "Thanks, confirmed."));
        assert_ne!(
            out.status.code(),
            Some(0),
            "{point}: no answer, held as uncertain"
        );
        assert!(w.d.wait_exit(Duration::from_secs(10)).unwrap().is_some());
        w.d.start().unwrap();
        let (code, op) = w.operation(&["1"]);
        assert_eq!(
            (code, &op["outcome"]),
            (6, &json!("unknown")),
            "{point}: {op}"
        );
        let replay = w.reply(&saved, "Thanks, confirmed.");
        assert_eq!(replay["status"], "unknown", "{point}: {replay}");
        assert_eq!(w.submissions(), reached, "{point}: not attempted again");
    }
}

#[test]
fn it_never_attempts_on_a_thread_that_has_an_unknown_operation() {
    // §FS-sending.9, §FS-sending.3: every other request is refused, across a restart too.
    let mut w = World::new();
    supplier_thread(&w);
    let saved = w.target("k1");
    w.script(json!({"do": "fault", "point": "silence"}));
    assert_eq!(w.reply(&saved, "See you Monday")["status"], "unknown");
    let blocked = json!({"status": "refused", "note":
        "mail-me: blocked: operation 1 may have been accepted; nothing sent"});
    assert_eq!(w.reply(&saved, "Sorry, wrong date"), blocked);
    w.d.restart().unwrap();
    let current = w.target("k1");
    assert_eq!(w.reply(&current, "Sorry, wrong date"), blocked);
    let file = w.body_file("program.txt", b"Sorry, wrong date");
    let target = current.to_string();
    let (code, _, err) = w.akoe(&[
        "send",
        "--account",
        MAIL_ME,
        "--as",
        "crop-warden",
        "--key",
        "fix-1",
        "--body-file",
        &file,
        "--reply-to",
        &target,
    ]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(
        err.trim_end(),
        "mail-me: refused: blocked: operation 1 may have been accepted"
    );
    assert_eq!(w.submissions(), 1);
}

#[test]
fn it_never_reports_success_before_the_network_s_known_acceptance() {
    // §FS-sending.9, §FS-interfaces.4.3.1: in flight, nothing is success.
    let w = World::new();
    supplier_thread(&w);
    let saved = w.target("k1");
    w.script(json!({"do": "hang"}));
    let mut forge = w.spawn_reply(&saved, "Thanks, confirmed.");
    eventually("the submission", || w.submissions() == 1);
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        forge.try_wait().unwrap().is_none(),
        "no answer before the network's"
    );
    let (code, op) = w.operation(&["1"]);
    assert_eq!((code, &op["outcome"]), (6, &json!(null)), "{op}");
    w.script(json!({"do": "release", "outcome": "accepted"}));
    let out = forge.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(w.typed(&out), json!({"status": "accepted"}));
    assert_eq!(w.operation(&["1"]).0, 0);
}

#[test]
fn it_never_admits_a_never_sent_draft_older_than_its_thread() {
    // §FS-sending.9, §FS-sending.5.3: a draft at generation 3 after the thread reached 4.
    let w = World::new();
    supplier_thread(&w);
    let draft = w.target("k1");
    let o4 = "<o4@supplier.example.org>";
    let ids = [THREAD[0], THREAD[1], THREAD[2], o4];
    w.deliver(
        &ids,
        vec![supplier(o4, "2026-10-07T15:00:00Z", "Make it twelve.")],
    );
    assert_eq!(w.target("k1")["generation"], 4);
    let answer = w.reply(&draft, "Ten crates, confirmed.");
    assert_eq!(answer["status"], "refused", "{answer}");
    assert_eq!(w.submissions(), 0);
    assert_eq!(w.operation(&["1"]).0, 5, "nothing was admitted");
}

#[test]
fn it_never_changes_an_admitted_operation_s_payload() {
    // §FS-sending.9, §FS-interfaces.4.1.1: other words, or recipients reordered, are refused.
    let w = World::new();
    let to = ["orders@supplier.example.org", "sales@supplier.example.org"];
    let (code, first, _) = send(&w, "lead-3", &to, "Two sacks of Agria.");
    assert_eq!((code, &first["operation"]), (0, &json!(1)), "{first}");
    let (code, _, err) = send(&w, "lead-3", &to, "Three sacks of Agria.");
    assert_eq!(code, 2, "{err}");
    assert!(err.starts_with("mail-me: refused: "), "{err}");
    let reordered = [to[1], to[0]];
    assert_eq!(send(&w, "lead-3", &reordered, "Two sacks of Agria.").0, 2);
    let (code, replay, _) = send(&w, "lead-3", &to, "Two sacks of Agria.");
    assert_eq!(code, 0, "{replay}");
    assert_eq!(
        (&replay["operation"], &replay["attempted_now"]),
        (&json!(1), &json!(false))
    );
    assert_eq!(w.submissions(), 1);
}

#[test]
fn it_never_sends_again_to_repair_what_failed_after_acceptance() {
    // §FS-sending.9's example: the filing is tried again, and a rerun sends nothing.
    let w = World::with(&account(""), &[("AKOE_FOLLOW_UP_EVERY_MS", "50")]);
    for _ in 0..2 {
        w.script(json!({"do": "follow-up-fails", "why": "APPEND timed out"}));
    }
    let to = ["orders@supplier.example.org"];
    assert_eq!(send(&w, "lead-12-outreach-1", &to, "Seed potatoes?").0, 0);
    eventually("the third filing", || w.records("follow-up").len() >= 3);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(w.records("follow-up").len(), 3, "done, so not owed again");
    // crop-warden's mirror failed; its rerun finds the acceptance recorded.
    let (code, again, _) = send(&w, "lead-12-outreach-1", &to, "Seed potatoes?");
    assert_eq!(
        (code, &again["attempted_now"]),
        (0, &json!(false)),
        "{again}"
    );
    assert_eq!(w.submissions(), 1);
}

#[test]
fn it_never_sends_because_something_was_received() {
    // §FS-sending.9, §FS-record.5: reading answers nothing on the network.
    let w = World::new();
    supplier_thread(&w);
    assert_eq!(w.refresh().len(), 1);
    let (code, _, _) = w.akoe(&["wait", "--account", MAIL_ME, "--after", ""]);
    assert_eq!(code, 0);
    let (code, thread, _) = w.akoe(&["thread", "--account", MAIL_ME, "k1"]);
    assert_eq!(code, 0, "{thread}");
    assert_eq!(w.submissions(), 0);
    assert!(w.records("visible").is_empty());
    assert!(w.records("follow-up").is_empty());
}

#[test]
fn it_never_resubmits_on_its_own() {
    // §FS-sending.9, §FS-sending.3: no retry loop, across timer passes and a restart.
    let env = [("AKOE_FOLLOW_UP_EVERY_MS", "50")];
    let mut w = World::with(&account(""), &env);
    w.script(json!({"do": "fault", "point": "reset"}));
    w.script(json!({"do": "reject", "why": "550 mailbox unavailable"}));
    let to = ["orders@supplier.example.org"];
    assert_eq!(send(&w, "lead-4", &to, "Four sacks.").0, 6);
    assert_eq!(send(&w, "lead-5", &to, "Five sacks.").0, 3);
    std::thread::sleep(Duration::from_millis(400));
    w.d.stop().unwrap();
    w.d.start_with(&env).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(w.submissions(), 2);
    assert_eq!(w.operation(&["--key", "lead-4"]).0, 6);
    assert_eq!(w.operation(&["--key", "lead-5"]).0, 3);
}
