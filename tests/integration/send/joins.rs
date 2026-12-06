//! The attempt belongs to `akoed`, not to the client: a request identical to
//! one in flight joins it, the account answers reads meanwhile, and a client
//! killed at its timeout leaves the attempt to finish and be recorded
//! (§AR-overview.4.2, §AR-ledger.2 step 1, §AR-ledger.3).

use std::time::Duration;

use akoe_model::OperationNumber;
use akoe_rpc::ClientError;
use akoe_rpc::request::SendRequest;
use serde_json::json;

use super::{akoe_operation, command, daemon, eventually};

fn request(key: &str) -> SendRequest {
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
