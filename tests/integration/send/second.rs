//! A second `akoed` started on a home a live one serves stops before it opens
//! any store: one account's store has exactly one writer, and recovery settles
//! only a daemon that stopped, never the in-flight operations of one that runs
//! (§AR-overview.3, §AR-overview.5, §AR-ledger.4).

use std::process::{Command, Stdio};

use akoe_model::{OperationNumber, Outcome};
use akoe_rpc::AKOE_SOCKET_DIR;
use akoe_rpc::request::SendRequest;
use akoe_testkit::akoed::{HOME_ENV, KILL_ENV};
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
fn a_second_akoed_on_a_served_home_stops_before_it_settles_anything() {
    let (mut d, fake) = daemon();
    d.start().unwrap();
    command(&fake, json!({"do": "hang"}));
    let first = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-11")))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    let second = Command::new(&d.binaries().akoed)
        .env(HOME_ENV, d.home())
        .env(AKOE_SOCKET_DIR, d.socket_dir().dir())
        .env_remove(KILL_ENV)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&second.stderr);
    assert_eq!(second.status.code(), Some(71), "{said}");
    assert!(said.contains("another akoed"), "{said}");
    assert!(!said.contains("recovered"), "{said}");
    let (code, view) = akoe_operation(&d, &["--key", "lead-11"]);
    assert_eq!((code, &view["state"]), (6, &json!("attempting")), "{view}");
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    let answer = first.join().unwrap().unwrap();
    assert_eq!(
        (answer.operation, answer.outcome),
        (Some(OperationNumber(1)), Outcome::Accepted)
    );
    let (code, view) = akoe_operation(&d, &["--key", "lead-11"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
}
