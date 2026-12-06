//! The attempt belongs to `akoed`, not to the client: a request identical to
//! one in flight joins it, the account answers reads meanwhile, and a client
//! killed at its timeout leaves the attempt to finish and be recorded; an
//! outcome whose record did not commit is recorded again, never left for a
//! request to join an attempt nothing runs (§AR-overview.4.2, §AR-ledger.2
//! step 1, §AR-ledger.3).

use std::time::Duration;

use akoe_model::OperationNumber;
use akoe_rpc::request::SendRequest;
use akoe_rpc::{ClientError, ErrorCode};
use akoe_store::Store;
use serde_json::json;

use super::{akoe_operation, command, daemon, eventually};

pub(super) fn request(key: &str) -> SendRequest {
    SendRequest {
        account: "mail-me".parse().unwrap(),
        as_project: "crop-warden".parse().unwrap(),
        key: key.parse().unwrap(),
        to: vec!["ana@example.com".into()],
        cc: vec![],
        subject: Some("Seed potatoes".into()),
        label: None,
        body: "Two sacks, please.".into(),
        reply_to: None,
    }
}

#[test]
fn an_identical_request_joins_the_attempt_in_flight_and_both_are_answered() {
    // §AR-ledger.2 step 1: the joiner starts none and is told so.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    command(&fake, json!({"do": "hang"}));
    let first = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-7")))
    };
    eventually("the first submission", || fake.submissions().unwrap() == 1);
    let second = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-7")))
    };
    // The account still answers while the attempt hangs (§AR-ledger.3).
    let (code, view) = akoe_operation(&d, &["--key", "lead-7"]);
    assert_eq!(
        (code, &view["state"], &view["outcome"]),
        (6, &json!("attempting"), &json!(null))
    );
    // §AR-rpc.2.5: the outcome is null, written, while the attempt runs.
    assert!(view.as_object().unwrap().contains_key("outcome"), "{view}");
    std::thread::sleep(Duration::from_millis(100));
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    let first = first.join().unwrap().unwrap();
    let second = second.join().unwrap().unwrap();
    assert_eq!(
        (first.operation, second.operation),
        (Some(OperationNumber(1)), Some(OperationNumber(1)))
    );
    assert_eq!((first.attempted_now, second.attempted_now), (true, false));
    assert_eq!(first.exit_code(), 0);
    assert_eq!(second.exit_code(), 0);
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn a_client_gone_at_its_timeout_leaves_the_attempt_to_be_recorded() {
    // §AR-overview.4.2's example: ephor kills the client; akoed records.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    command(&fake, json!({"do": "hang"}));
    let impatient = d.client().with_timeout(Duration::from_millis(300));
    match impatient.call(request("lead-8")) {
        Err(ClientError::Io(_)) => {}
        other => panic!("the client should have timed out: {other:?}"),
    }
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    eventually("the outcome", || {
        akoe_operation(&d, &["--key", "lead-8"]).1["outcome"] == "accepted"
    });
    let replay = d.client().call(request("lead-8")).unwrap();
    assert_eq!(
        (replay.operation, replay.attempted_now),
        (Some(OperationNumber(1)), false)
    );
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn an_outcome_whose_record_did_not_commit_is_recorded_again_for_its_replay() {
    // §AR-ledger.3: the record is not a submission, so it is tried again; a replay
    // that finds the operation still attempting never joins an attempt nothing runs.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    command(&fake, json!({"do": "hang"}));
    let first = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-9")))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    // Another writer holds the store, so the record's transaction cannot begin.
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    let held = store.begin().unwrap();
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    match first.join().unwrap() {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::Internal);
            assert!(e.message.contains("was not recorded"), "{}", e.message);
        }
        other => panic!("the record should have failed: {other:?}"),
    }
    drop(held);
    drop(store);
    let (code, view) = akoe_operation(&d, &["--key", "lead-9"]);
    assert_eq!((code, &view["state"]), (6, &json!("attempting")), "{view}");
    let patient = d.client().with_timeout(Duration::from_secs(15));
    let replay = patient.call(request("lead-9")).unwrap();
    assert_eq!(
        (replay.operation, replay.outcome, replay.attempted_now),
        (
            Some(OperationNumber(1)),
            akoe_model::Outcome::Accepted,
            false
        )
    );
    let (code, view) = akoe_operation(&d, &["--key", "lead-9"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
    assert_eq!(
        fake.submissions().unwrap(),
        1,
        "the record is not a submission"
    );
}

#[test]
fn an_outcome_whose_record_did_not_commit_is_recorded_by_the_next_pass() {
    // §AR-ledger.3: with no replay, the follow-up pass records the held outcome, so an
    // acceptance is not left attempting, to become unknown at the next start.
    let (mut d, fake) = daemon();
    d.start_with(&[("AKOE_FOLLOW_UP_EVERY_MS", "100")]).unwrap();
    command(&fake, json!({"do": "hang"}));
    let first = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-10")))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    let held = store.begin().unwrap();
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    assert!(first.join().unwrap().is_err(), "the record failed");
    drop(held);
    drop(store);
    eventually("the outcome recorded", || {
        akoe_operation(&d, &["--key", "lead-10"]).1["state"] == "accepted"
    });
    d.restart().unwrap();
    let (code, view) = akoe_operation(&d, &["--key", "lead-10"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
    assert_eq!(fake.submissions().unwrap(), 1);
}

/// Sends `key`, whose acceptance cannot be recorded while another writer
/// holds the store, then lets the store go: the outcome is held, and the
/// operation is still `attempting` in the store.
pub(super) fn held_acceptance(
    d: &akoe_testkit::Akoed,
    fake: &akoe_testkit::FakeAccount,
    key: &str,
) {
    command(fake, json!({"do": "hang"}));
    let first = {
        let c = d.client();
        let r = request(key);
        std::thread::spawn(move || c.call(r))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    let held = store.begin().unwrap();
    command(fake, json!({"do": "release", "outcome": "accepted"}));
    assert!(first.join().unwrap().is_err(), "the record failed");
    drop(held);
    drop(store);
    let (code, view) = akoe_operation(d, &["--key", key]);
    assert_eq!((code, &view["state"]), (6, &json!("attempting")), "{view}");
}

#[test]
fn an_outcome_held_when_its_account_restarts_is_recorded_before_the_store_reopens() {
    // §AR-ledger.3.1: the actor records a held outcome as it stops, so a reload's
    // recovery never settles a known acceptance `unknown`.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    held_acceptance(&d, &fake, "lead-11");
    let edited = super::MAIL_ME.replace("archive = \"Archive\"", "archive = \"Old\"");
    d.write_config(super::MAIN, &[("mail-me", &edited)])
        .unwrap();
    let out = d.akoe(&["reload"], None).unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let (code, view) = akoe_operation(&d, &["--key", "lead-11"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn an_outcome_held_when_akoed_stops_is_recorded_before_it_exits() {
    // §AR-ledger.3.1: the same at a stop, so the next start's recovery finds it recorded.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    held_acceptance(&d, &fake, "lead-12");
    d.restart().unwrap();
    let (code, view) = akoe_operation(&d, &["--key", "lead-12"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn an_outcome_held_is_recorded_at_akoed_s_stop_while_another_attempt_holds_the_account() {
    // §AR-ledger.3.1: a stop records it although a hung attempt on another key holds the
    // account's actor past the stop's grace, so recovery settles only that one `unknown`.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    held_acceptance(&d, &fake, "lead-13");
    command(&fake, json!({"do": "hang"}));
    let hung = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-14")))
    };
    eventually("the second submission", || fake.submissions().unwrap() == 2);
    d.restart().unwrap();
    assert!(hung.join().unwrap().is_err(), "akoed stopped during it");
    let (code, view) = akoe_operation(&d, &["--key", "lead-13"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
    let (code, view) = akoe_operation(&d, &["--key", "lead-14"]);
    assert_eq!((code, &view["state"]), (6, &json!("unknown")), "{view}");
    assert_eq!(fake.submissions().unwrap(), 2);
}
