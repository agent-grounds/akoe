//! `akoe send` killed at each point of its attempt, on a mail account of the
//! fake network: admitted and never marked, it is `rejected` and may be sent
//! again; marked, submitted or not, it is `unknown`, `akoe operation` exits 6,
//! a replay submits nothing, and only a person's finding frees the key
//! (§FS-sending.2, §FS-sending.5.1, §FS-sending.9, §FS-interfaces.4.3).

use std::process::{Command, Stdio};
use std::time::Duration;

use akoe_rpc::AKOE_SOCKET_DIR;
use akoe_testkit::akoed::HOME_ENV;
use akoe_testkit::{Akoed, FakeAccount};
use serde_json::json;

use super::{
    KILL_AT, Run, akoe, attention, command, died, eventually, main_config, operation, records,
    scene,
};

/// `mail-me` on the fake network, which crop-warden may send on.
const MAIL_ME: &str = r#"network = "mail"
senders = ["crop-warden"]

[mail]
address = "owner@example.org"
imap = { host = "imap.example.org" }
smtp = { host = "smtp.example.org" }

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#;

/// The caller key of FS-interfaces.4.3's example.
const KEY: &str = "lead-12-outreach-1";

/// How often the restarted daemon runs its follow-up pass, so a test sees
/// several passes go by without a submission.
const FOLLOW_UP: (&str, &str) = ("AKOE_FOLLOW_UP_EVERY_MS", "50");

fn daemon() -> (Akoed, FakeAccount) {
    let d = Akoed::new().expect("the test binaries are built");
    let main = main_config("mail-me", "mail", "owner@example.org");
    d.write_config(&main, &[("mail-me", MAIL_ME)]).unwrap();
    let fake = d.fake("mail-me").unwrap();
    (d, fake)
}

/// `akoe send`'s arguments as crop-warden, under `KEY`, of `body` to the
/// supplier.
fn send_args(d: &Akoed, body: &str) -> Vec<String> {
    let file = d.home().join("body.txt");
    std::fs::write(&file, body).unwrap();
    let file = file.to_str().unwrap();
    [
        "send",
        "--account",
        "mail-me",
        "--as",
        "crop-warden",
        "--key",
        KEY,
        "--to",
        super::SUPPLIER,
        "--subject",
        "Seed potatoes",
        "--body-file",
        file,
    ]
    .map(String::from)
    .to_vec()
}

/// `akoe send` of `body`, waited for.
fn send(d: &Akoed, body: &str) -> Run {
    let args = send_args(d, body);
    akoe(d, &args.iter().map(String::as_str).collect::<Vec<_>>())
}

fn submissions(fake: &FakeAccount) -> usize {
    records(fake, "submission").len()
}

/// Starts `akoed` to die at `point`, sends, and starts it again cleanly.
fn killed_at(point: &str) -> (Akoed, FakeAccount) {
    let (mut d, fake) = daemon();
    d.start_with(&[(KILL_AT, point)]).unwrap();
    let killed = send(&d, "Three sacks, please.");
    assert_eq!(
        killed.code, 69,
        "{point}: akoed stopped running: {killed:?}"
    );
    died(&mut d, point);
    d.start_with(&[FOLLOW_UP]).unwrap();
    (d, fake)
}

#[test]
fn a_send_killed_after_admission_is_rejected_and_may_be_sent_again() {
    // §FS-sending.2: never attempted, so rejected; §FS-sending.5.1: tried again as a new operation.
    let (d, fake) = killed_at("after-admit");
    assert_eq!(submissions(&fake), 0);
    let op = operation(&d, "mail-me", &["--key", KEY]);
    assert_eq!(op.code, 3, "{op:?}");
    assert_eq!(op.out["outcome"], "rejected", "{op:?}");
    assert_eq!(
        op.out["note"],
        "not attempted: Akoe stopped before the attempt"
    );
    let again = send(&d, "Three sacks, please.");
    assert_eq!(again.code, 0, "{again:?}");
    assert_eq!(again.out["operation"], 2);
    assert_eq!(again.out["outcome"], "accepted");
    assert_eq!(again.out["attempted_now"], true);
    assert_eq!(submissions(&fake), 1);
    let newest = operation(&d, "mail-me", &["--key", KEY]);
    assert_eq!((newest.code, &newest.out["number"]), (0, &json!(2)));
}

#[test]
fn a_send_killed_once_marked_is_unknown_and_never_submitted_again() {
    // §FS-interfaces.4.3's example: after a crash the key reads unknown, exit 6.
    for (point, reached) in [
        ("after-mark", 0),
        ("after-submit", 1),
        ("before-outcome-commit", 1),
    ] {
        let (d, fake) = killed_at(point);
        assert_eq!(submissions(&fake), reached, "{point}");
        let op = operation(&d, "mail-me", &["--key", KEY]);
        assert_eq!(op.code, 6, "{point}: {op:?}");
        assert_eq!(op.out["outcome"], "unknown", "{point}: {op:?}");
        assert_eq!(op.out["as"], "crop-warden", "{point}");
        // §FS-sending.5.1: an exact replay is answered from the ledger.
        let replay = send(&d, "Three sacks, please.");
        assert_eq!(replay.code, 6, "{point}: {replay:?}");
        assert_eq!(replay.out["operation"], 1, "{point}");
        assert_eq!(replay.out["outcome"], "unknown", "{point}");
        assert_eq!(replay.out["attempted_now"], false, "{point}");
        // §FS-sending.9: the payload never changes under its key.
        let changed = send(&d, "Four sacks, please.");
        assert_eq!(changed.code, 2, "{point}: {changed:?}");
        // §FS-sending.9: no retry loop; follow-up passes go by and send nothing.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(submissions(&fake), reached, "{point}: nothing resubmitted");
        assert_eq!(records(&fake, "follow-up").len(), 0, "{point}");
    }
}

#[test]
fn a_killed_send_found_not_sent_is_sent_once_more_and_found_sent_is_done() {
    // §FS-sending.5.1: a finding of not-sent frees the words; sent answers success.
    let (d, fake) = killed_at("after-mark");
    let resolved = akoe(&d, &["resolve", "mail-me", "1", "not-sent"]);
    assert_eq!(resolved.code, 0, "{resolved:?}");
    let op = operation(&d, "mail-me", &["1"]);
    assert_eq!(
        (op.code, &op.out["finding"]["finding"]),
        (3, &json!("not-sent"))
    );
    let again = send(&d, "Three sacks, please.");
    assert_eq!(
        (again.code, &again.out["operation"]),
        (0, &json!(2)),
        "{again:?}"
    );
    assert_eq!(submissions(&fake), 1, "the network got the words once");

    let (d, fake) = killed_at("after-submit");
    let resolved = akoe(&d, &["resolve", "mail-me", "1", "sent"]);
    assert_eq!(resolved.code, 0, "{resolved:?}");
    let replay = send(&d, "Three sacks, please.");
    assert_eq!(replay.code, 0, "{replay:?}");
    assert_eq!(replay.out["operation"], 1);
    assert_eq!(replay.out["outcome"], "accepted");
    assert_eq!(replay.out["accepted_at"], json!(null));
    assert!(replay.out["note"].is_string(), "{replay:?}");
    assert_eq!(submissions(&fake), 1, "found sent, so never sent again");
}

#[test]
fn a_send_cut_off_by_a_power_loss_mid_submission_is_unknown_on_boot() {
    // §FS-sending.2: found in flight after a crash, unknown, and not attempted again.
    let (mut d, fake) = daemon();
    command(&fake, json!({"do": "hang"}));
    d.start().unwrap();
    let pending = Command::new(&d.binaries().akoe)
        .args(send_args(&d, "Three sacks, please."))
        .env(AKOE_SOCKET_DIR, d.socket_dir().dir())
        .env(HOME_ENV, d.home())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    eventually("the submission", || (submissions(&fake) == 1).then_some(()));
    d.kill().unwrap();
    let cut = Run::of(pending.wait_with_output().unwrap());
    assert_eq!(cut.code, 69, "{cut:?}");
    // The network the host boots into holds no answer for the lost session.
    scene(&fake, &[]);
    d.start_with(&[FOLLOW_UP]).unwrap();
    let op = operation(&d, "mail-me", &["--key", KEY]);
    assert_eq!(
        (op.code, &op.out["outcome"]),
        (6, &json!("unknown")),
        "{op:?}"
    );
    let replay = send(&d, "Three sacks, please.");
    assert_eq!(
        (replay.code, &replay.out["operation"]),
        (6, &json!(1)),
        "{replay:?}"
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(submissions(&fake), 1, "§FS-sending.9: never resubmitted");
    // §FS-interfaces.8: a program's unknown asks for the person as ephor's does.
    let asks = attention(&d);
    assert_eq!(asks["needs_response"], true, "{asks}");
    let item = &asks["matters"][0]["data"]["items"][0];
    assert_eq!(
        (&item["operation"], &item["kind"]),
        (&json!(1), &json!("send"))
    );
}
