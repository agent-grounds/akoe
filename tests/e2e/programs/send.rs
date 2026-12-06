//! `akoe send` against the built `akoed`: the example of §FS-interfaces.4.1,
//! its key replayed and refused, and the rules of §FS-interfaces.4.1.1.

use serde_json::json;

use super::{ACCOUNT, OWNER, SUPPLIER, Session, mail, mailbox};

#[test]
fn a_new_mail_is_accepted_and_names_the_conversation_akoe_issued() {
    // §FS-interfaces.4.1's example: lead 12's outreach, with its label, exits 0.
    let s = Session::new().started();
    let body = s.body("lead-12", b"Two sacks of Agria, delivered Friday?");
    let ran = s.akoe(&[
        "send",
        "--account",
        ACCOUNT,
        "--as",
        "crop-warden",
        "--key",
        "lead-12-outreach-1",
        "--to",
        SUPPLIER,
        "--subject",
        "Seed potatoes",
        "--label",
        "suppliers",
        "--body-file",
        &body,
    ]);
    assert_eq!(ran.code, 0, "{ran:?}");
    assert_eq!(ran.out.lines().count(), 1, "one JSON line: {ran:?}");
    let out = ran.json();
    let keys: Vec<&str> = out
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    for key in [
        "operation",
        "key",
        "outcome",
        "accepted_at",
        "attempted_now",
        "conversation",
    ] {
        assert!(keys.contains(&key), "{key} in {out}");
    }
    assert_eq!(out["operation"], json!(1));
    assert_eq!(out["key"], json!("lead-12-outreach-1"));
    assert_eq!(out["outcome"], json!("accepted"));
    assert_eq!(out["attempted_now"], json!(true));
    assert!(out["accepted_at"].as_str().unwrap().ends_with('Z'), "{out}");
    assert_eq!(out["conversation"], json!("k1"), "issued at admission");
    assert_eq!(s.submissions(), 1);
    // crop-warden stores k1; once the sent mail is observed, messages reports it.
    let sent = s.submitted_ids().remove(0);
    let mut own = mail(&sent, OWNER, SUPPLIER, "2026-12-01T09:00:00Z", "");
    own["words"] = json!("Two sacks of Agria, delivered Friday?");
    s.command(mailbox(&[&sent], vec![own]));
    let answer = s.messages();
    let ids: Vec<&str> = answer
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["k1"], "{answer}");
}

#[test]
fn the_same_key_replays_its_outcome_and_any_changed_payload_is_refused() {
    // §FS-interfaces.4.1, §FS-interfaces.4.1.1: recipients, subject, label and body are frozen.
    let s = Session::new().started();
    let two = [
        "--to",
        SUPPLIER,
        "--to",
        "bo@example.com",
        "--subject",
        "Seed potatoes",
    ];
    let first = s.send("lead-12-outreach-1", &two, "Two sacks of Agria.");
    assert_eq!(first.code, 0, "{first:?}");
    let again = s.send("lead-12-outreach-1", &two, "Two sacks of Agria.");
    assert_eq!(again.code, 0, "{again:?}");
    let (a, b) = (first.json(), again.json());
    assert_eq!(b["operation"], a["operation"]);
    assert_eq!(b["conversation"], a["conversation"]);
    assert_eq!(b["accepted_at"], a["accepted_at"]);
    assert_eq!(b["attempted_now"], json!(false), "found, not attempted");
    let body = s.send("lead-12-outreach-1", &two, "Three sacks of Agria.");
    assert_eq!(body.code, 2, "{body:?}");
    assert_eq!(
        body.line(),
        "mail-sourcing: refused: key lead-12-outreach-1 is operation 1 with a different body"
    );
    assert!(body.out.is_empty(), "a refusal prints nothing on stdout");
    let swapped = [
        "--to",
        "bo@example.com",
        "--to",
        SUPPLIER,
        "--subject",
        "Seed potatoes",
    ];
    let changed: [&[&str]; 4] = [
        &swapped,
        &[
            "--to",
            SUPPLIER,
            "--to",
            "bo@example.com",
            "--subject",
            "Seed onions",
        ],
        &[&two[..], &["--label", "suppliers"]].concat(),
        &[&two[..], &["--cc", "cy@example.com"]].concat(),
    ];
    for dest in changed {
        let ran = s.send("lead-12-outreach-1", dest, "Two sacks of Agria.");
        assert_eq!(ran.code, 2, "{dest:?}: {ran:?}");
        assert!(
            ran.line().starts_with("mail-sourcing: refused: "),
            "{ran:?}"
        );
    }
    assert_eq!(s.submissions(), 1, "nothing but the first went out");
}

#[test]
fn a_body_that_cannot_be_read_or_is_not_utf8_exits_64_and_admits_nothing() {
    // §FS-interfaces.4.1.1, §FS-interfaces.4.5: a usage error, never a refusal.
    let s = Session::new().started();
    let latin1 = s.body("latin1", b"Caf\xe9 au lait");
    let missing = s.d.home().join("no-such-body.txt");
    for file in [latin1.as_str(), missing.to_str().unwrap()] {
        let ran = s.akoe(&[
            "send",
            "--account",
            ACCOUNT,
            "--as",
            "crop-warden",
            "--key",
            "lead-1",
            "--to",
            SUPPLIER,
            "--body-file",
            file,
        ]);
        assert_eq!(ran.code, 64, "{ran:?}");
        assert!(ran.out.is_empty(), "{ran:?}");
    }
    let ran = s.send("lead-1", &["--reply-to", "k1"], "Thanks.");
    assert_eq!(ran.code, 64, "a --reply-to that is not JSON: {ran:?}");
    let ran = s.akoe(&["send", "--account", ACCOUNT, "--colour", "red"]);
    assert_eq!(ran.code, 64, "an option akoe does not take: {ran:?}");
    assert_eq!(s.submissions(), 0);
    let op = s.akoe(&["operation", "--account", ACCOUNT, "--key", "lead-1"]);
    assert_eq!(op.code, 5, "nothing was admitted: {op:?}");
}

#[test]
fn a_body_too_long_for_one_request_exits_70_naming_the_limit_and_admits_nothing() {
    // §FS-interfaces.4.1.1: never 69, so a program does not retry a send that cannot succeed.
    let s = Session::new().started();
    let body = "\u{0436}".repeat(33 * 1024 * 1024);
    let file = s.body("long", body.as_bytes());
    let ran = s.akoe(&[
        "send",
        "--account",
        ACCOUNT,
        "--as",
        "crop-warden",
        "--key",
        "lead-9",
        "--to",
        SUPPLIER,
        "--body-file",
        &file,
    ]);
    assert_eq!(ran.code, 70, "{ran:?}");
    assert!(ran.out.is_empty(), "{ran:?}");
    assert_eq!(
        ran.line(),
        "mail-sourcing: the request runs past 67108864 bytes"
    );
    let op = s.akoe(&["operation", "--account", ACCOUNT, "--key", "lead-9"]);
    assert_eq!(op.code, 5, "nothing was admitted: {op:?}");
    assert_eq!(s.submissions(), 0);
}

#[test]
fn a_project_the_account_does_not_name_is_refused_and_an_unknown_account_is_not_found() {
    // §FS-interfaces.4: 2 refused, nothing admitted; 5 no such account.
    let s = Session::new().started();
    let file = s.body("rhei", b"Two sacks.");
    let ran = s.akoe(&[
        "send",
        "--account",
        ACCOUNT,
        "--as",
        "rhei",
        "--key",
        "lead-2",
        "--to",
        SUPPLIER,
        "--body-file",
        &file,
    ]);
    assert_eq!(ran.code, 2, "{ran:?}");
    assert!(
        ran.line().starts_with("mail-sourcing: refused: "),
        "{ran:?}"
    );
    assert!(ran.line().contains("rhei"), "{ran:?}");
    let ran = s.akoe(&[
        "send",
        "--account",
        "mail-other",
        "--as",
        "crop-warden",
        "--key",
        "lead-2",
        "--to",
        SUPPLIER,
        "--body-file",
        &file,
    ]);
    assert_eq!(ran.code, 5, "{ran:?}");
    assert!(ran.line().starts_with("mail-other: "), "{ran:?}");
    assert_eq!(s.submissions(), 0);
}

#[test]
fn a_rejection_exits_3_and_an_unknown_exits_6_both_naming_the_conversation() {
    // §FS-interfaces.4: a program reading only the exit code never takes unknown for success.
    let s = Session::new().started();
    s.command(json!({"do": "reject", "why": "550 mailbox unavailable"}));
    let rejected = s.send_lead("lead-3", "Four sacks.");
    assert_eq!(rejected.code, 3, "{rejected:?}");
    let out = rejected.json();
    assert_eq!(out["outcome"], json!("rejected"));
    assert_eq!(out["conversation"], json!("k1"));
    assert_eq!(out["accepted_at"], json!(null));
    s.command(json!({"do": "unknown", "why": "the connection reset after the final dot"}));
    let unknown = s.send_lead("lead-4", "Five sacks.");
    assert_eq!(unknown.code, 6, "{unknown:?}");
    let out = unknown.json();
    assert_eq!(out["outcome"], json!("unknown"));
    assert_eq!(out["conversation"], json!("k2"));
    assert_eq!(out["accepted_at"], json!(null));
    let replay = s.send_lead("lead-4", "Five sacks.");
    assert_eq!(replay.code, 6, "the replay is still unknown: {replay:?}");
    assert_eq!(replay.json()["attempted_now"], json!(false));
    assert_eq!(s.submissions(), 2);
}

#[test]
fn an_unknown_a_person_found_sent_replays_as_accepted_with_no_acceptance_time() {
    // §FS-interfaces.4.1.1: accepted, "accepted_at": null and a note, exit 0.
    let s = Session::new().started();
    s.command(json!({"do": "fault", "point": "silence"}));
    let ran = s.send_lead("lead-5", "Six sacks.");
    assert_eq!(ran.code, 6, "{ran:?}");
    let resolved = s.akoe(&["resolve", ACCOUNT, "1", "sent"]);
    assert_eq!(resolved.code, 0, "{resolved:?}");
    let replay = s.send_lead("lead-5", "Six sacks.");
    assert_eq!(replay.code, 0, "{replay:?}");
    let out = replay.json();
    assert_eq!(out["outcome"], json!("accepted"));
    assert_eq!(out["accepted_at"], json!(null));
    assert!(
        out["note"].as_str().is_some_and(|n| n.contains("sent")),
        "{out}"
    );
    assert_eq!(s.submissions(), 1, "a finding sends nothing");
}

#[test]
fn a_reply_to_refuses_recipients_and_a_subject_beside_it() {
    // §FS-interfaces.4.1.1: with --reply-to the recipients and subject are the conversation's.
    let s = Session::new();
    s.command(mailbox(
        &["<o1@supplier.example.org>"],
        vec![mail(
            "<o1@supplier.example.org>",
            SUPPLIER,
            OWNER,
            "2026-12-01T08:00:00Z",
            "How many sacks?",
        )],
    ));
    let s = s.started();
    // A program learns of the thread from its first poll, as crop-warden's does.
    assert_eq!(
        s.akoe(&["wait", "--account", ACCOUNT, "--after", ""]).code,
        0
    );
    let thread = s.akoe(&["thread", "--account", ACCOUNT, "k1"]);
    assert_eq!(thread.code, 0, "{thread:?}");
    let descriptor = thread.json()["units"][0]["reply"].to_string();
    for extra in [
        ["--to", SUPPLIER],
        ["--cc", "bo@example.com"],
        ["--subject", "Seed potatoes"],
    ] {
        let dest = [&["--reply-to", descriptor.as_str()][..], &extra].concat();
        let ran = s.send("lead-6", &dest, "Two sacks.");
        assert_eq!(
            ran.code, 64,
            "a usage error, nothing admitted: {extra:?}: {ran:?}"
        );
        assert!(ran.out.is_empty(), "{ran:?}");
    }
    assert_eq!(s.submissions(), 0);
}
