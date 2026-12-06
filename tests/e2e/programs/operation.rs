//! `akoe operation` against the built `akoed`: the example of
//! §FS-interfaces.4.3 after a crash, its exits by outcome and finding, the
//! newest operation under a key tried again, one still in flight
//! (§FS-interfaces.4.3.1), and a finding with the evidence beside it
//! (§FS-interfaces.4.3.2).

use std::os::unix::fs::MetadataExt;
use std::time::Duration;

use akoe_model::Timestamp;
use serde_json::json;

use super::{ACCOUNT, OWNER, Ran, SUPPLIER, Session, mail, mailbox, records};
use crate::sending::within;

fn operation(s: &Session, which: &[&str]) -> Ran {
    let mut args = vec!["operation", "--account", ACCOUNT];
    args.extend_from_slice(which);
    s.akoe(&args)
}

#[test]
fn after_a_crash_the_operation_reads_unknown_and_the_program_sends_nothing_again() {
    // §FS-interfaces.4.3's example: crop-warden reads "unknown", exit 6, and asks a person.
    let mut s = Session::new();
    s.d.start_with(&[("AKOE_KILL_AT", "after-submit")]).unwrap();
    let ran = s.send_lead("lead-12-outreach-1", "Two sacks of Agria.");
    assert_eq!(ran.code, 69, "akoed died under the send: {ran:?}");
    assert!(s.d.wait_exit(Duration::from_secs(10)).unwrap().is_some());
    s.d.start().unwrap();
    let op = operation(&s, &["--key", "lead-12-outreach-1"]);
    assert_eq!(op.code, 6, "{op:?}");
    assert_eq!(op.out.lines().count(), 1, "one JSON line: {op:?}");
    let view = op.json();
    assert_eq!(view["number"], json!(1));
    assert_eq!(view["outcome"], json!("unknown"));
    assert_eq!(view["as"], json!("crop-warden"), "{view}");
    assert_eq!(operation(&s, &["1"]).json(), view, "by number, the same");
    let again = s.send_lead("lead-12-outreach-1", "Two sacks of Agria.");
    assert_eq!(again.code, 6, "{again:?}");
    assert_eq!(again.json()["attempted_now"], json!(false));
    assert_eq!(s.submissions(), 1, "the second request made no submission");
}

#[test]
fn operation_exits_by_the_recorded_outcome_and_the_person_s_finding() {
    // §FS-interfaces.4.3: 0 accepted or found sent, 3 rejected or found not-sent, 6 unknown.
    let s = Session::new().started();
    assert_eq!(s.send_lead("lead-1", "One sack.").code, 0);
    s.command(json!({"do": "reject", "why": "550 mailbox unavailable"}));
    assert_eq!(s.send_lead("lead-2", "Two sacks.").code, 3);
    for n in 3..=4 {
        s.command(json!({"do": "unknown", "why": "the connection reset"}));
        assert_eq!(s.send_lead(&format!("lead-{n}"), "More sacks.").code, 6);
    }
    let exits: Vec<i32> = ["1", "2", "3", "4"]
        .iter()
        .map(|n| operation(&s, &[n]).code)
        .collect();
    assert_eq!(exits, [0, 3, 6, 6]);
    assert_eq!(s.akoe(&["resolve", ACCOUNT, "3", "sent"]).code, 0);
    assert_eq!(s.akoe(&["resolve", ACCOUNT, "4", "not-sent"]).code, 0);
    let found = operation(&s, &["--key", "lead-3"]);
    assert_eq!(found.code, 0, "found sent: {found:?}");
    assert_eq!(found.json()["finding"], json!("sent"), "{found:?}");
    let not_sent = operation(&s, &["--key", "lead-4"]);
    assert_eq!(
        not_sent.code, 3,
        "found not sent, may be tried again: {not_sent:?}"
    );
    let missing = operation(&s, &["9"]);
    assert_eq!(missing.code, 5, "{missing:?}");
    assert!(missing.line().starts_with("mail-sourcing: "), "{missing:?}");
    let missing = operation(&s, &["--key", "lead-99"]);
    assert_eq!(missing.code, 5, "{missing:?}");
}

#[test]
fn a_key_tried_again_after_a_definite_failure_answers_its_newest_operation() {
    // §FS-interfaces.4.3: for a key a definite failure was tried again under, the newest.
    let s = Session::new().started();
    s.command(json!({"do": "reject", "why": "550 mailbox unavailable"}));
    let first = s.send_lead("lead-7", "Seven sacks.");
    assert_eq!(first.code, 3, "{first:?}");
    let retry = s.send_lead("lead-7", "Seven sacks.");
    assert_eq!(retry.code, 0, "{retry:?}");
    assert_eq!(retry.json()["operation"], json!(2));
    let op = operation(&s, &["--key", "lead-7"]);
    assert_eq!((op.code, &op.json()["number"]), (0, &json!(2)), "{op:?}");
    assert_eq!(operation(&s, &["1"]).code, 3, "the first stays rejected");
    assert_eq!(s.submissions(), 2);
}

#[test]
fn an_operation_still_in_flight_has_no_outcome_and_exits_6() {
    // §FS-interfaces.4.3.1: neither success nor a definite failure. The fake holds the
    // attempt, so the send is released and joined before anything is asserted.
    let s = Session::new().started();
    s.command(json!({"do": "hang"}));
    let (reached, op, sent) = std::thread::scope(|scope| {
        let send = scope.spawn(|| s.send_lead("lead-8", "Eight sacks."));
        let reached = within(|| !records(&s.fake, "submission").is_empty());
        let op = operation(&s, &["--key", "lead-8"]);
        s.command(json!({"do": "release", "outcome": "accepted"}));
        (reached, op, send.join())
    });
    assert!(
        reached,
        "timed out waiting for the attempt to reach the network"
    );
    assert_eq!(op.code, 6, "{op:?}");
    let view = op.json();
    assert_eq!(view["outcome"], json!(null), "{view}");
    assert_eq!(view["state"], json!("attempting"), "{view}");
    let sent = sent.unwrap();
    assert_eq!(sent.code, 0, "{sent:?}");
    assert_eq!(operation(&s, &["--key", "lead-8"]).code, 0);
}

#[test]
fn a_finding_is_printed_with_when_and_by_whom_and_the_evidence_once_a_read_correlates_it() {
    // §FS-interfaces.4.3.2: `finding`, `found_at`, `found_by_uid`; `evidence` once there is some.
    let s = Session::new().started();
    s.command(json!({"do": "unknown", "why": "the connection reset"}));
    assert_eq!(s.send_lead("lead-12", "Two sacks of Agria.").code, 6);
    let before = operation(&s, &["1"]).json();
    for absent in ["finding", "found_at", "found_by_uid", "evidence"] {
        assert!(before.get(absent).is_none(), "{absent}: {before}");
    }
    assert_eq!(s.akoe(&["resolve", ACCOUNT, "1", "sent"]).code, 0);
    let op = operation(&s, &["1"]);
    assert_eq!(op.code, 0, "found sent: {op:?}");
    let view = op.json();
    assert_eq!(view["outcome"], json!("unknown"), "{view}");
    assert_eq!(view["finding"], json!("sent"), "{view}");
    let at = view["found_at"].as_str().unwrap_or_default();
    assert!(at.parse::<Timestamp>().is_ok(), "RFC 3339: {view}");
    let me = std::fs::metadata(s.d.home()).unwrap().uid();
    assert_eq!(
        view["found_by_uid"],
        json!(me),
        "the resolver's uid: {view}"
    );
    assert!(
        view.get("evidence").is_none(),
        "no read has seen it: {view}"
    );
    // The Sent copy is read: its Message-ID is the evidence, the finding unchanged.
    let sent = s.submitted_ids()[0].clone();
    let mut own = mail(&sent, OWNER, SUPPLIER, "2026-12-01T09:00:00Z", "");
    own["words"] = json!("Two sacks of Agria.");
    s.command(mailbox(&[&sent], vec![own]));
    let poll = s.akoe(&["wait", "--account", ACCOUNT, "--after", ""]);
    assert_eq!(poll.code, 0, "{poll:?}");
    let after = operation(&s, &["1"]).json();
    assert_eq!(after["evidence"], json!([sent]), "{after}");
    for kept in ["finding", "found_at", "found_by_uid"] {
        assert_eq!(after[kept], view[kept], "{kept}: {after}");
    }
}
