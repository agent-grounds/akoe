//! `akoed` killed at each of the ledger's kill points and started again: an
//! operation admitted and never attempted is `rejected` and may be tried
//! again; one marked `attempting`, submitted or not, is `unknown`, and its
//! replay submits nothing (§AR-ledger.3, §AR-ledger.4, §AR-testing.5).

use std::time::Duration;

use akoe_rpc::request::SendRequest;
use akoe_testkit::Akoed;
use akoe_testkit::FakeAccount;

use super::{akoe_operation, daemon};

fn request() -> SendRequest {
    SendRequest {
        account: "mail-me".parse().unwrap(),
        as_project: "crop-warden".parse().unwrap(),
        key: "lead-9".parse().unwrap(),
        to: vec!["bo@example.com".into()],
        cc: vec![],
        subject: Some("Seed potatoes".into()),
        label: None,
        body: "Three sacks.".into(),
        reply_to: None,
    }
}

/// Starts the daemon to die at `point`, sends, and starts it again cleanly.
fn killed_at(point: &str) -> (Akoed, FakeAccount) {
    let (mut d, fake) = daemon();
    d.start_with(&[("AKOE_KILL_AT", point)]).unwrap();
    assert!(
        d.client().call(request()).is_err(),
        "{point}: the daemon died"
    );
    let exit = d.wait_exit(Duration::from_secs(10)).unwrap();
    assert!(exit.is_some(), "{point}: the daemon is still running");
    d.restart().unwrap();
    (d, fake)
}

#[test]
fn killed_after_admission_the_operation_is_rejected_and_tried_again() {
    let (d, fake) = killed_at("after-admit");
    assert_eq!(fake.submissions().unwrap(), 0);
    let (code, view) = akoe_operation(&d, &["1"]);
    assert_eq!(
        (code, view["state"].as_str()),
        (3, Some("rejected")),
        "{view}"
    );
    let retried = d.client().call(request()).unwrap();
    assert_eq!(retried.operation.map(|n| n.0), Some(2));
    assert_eq!(retried.exit_code(), 0);
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn killed_once_marked_the_operation_is_unknown_and_nothing_is_resubmitted() {
    for (point, submitted) in [
        ("after-mark", 0),
        ("after-submit", 1),
        ("before-outcome-commit", 1),
    ] {
        let (d, fake) = killed_at(point);
        assert_eq!(fake.submissions().unwrap(), submitted, "{point}");
        let (code, view) = akoe_operation(&d, &["--key", "lead-9"]);
        assert_eq!(
            (code, view["state"].as_str()),
            (6, Some("unknown")),
            "{point}: {view}"
        );
        let replay = d.client().call(request()).unwrap();
        assert_eq!(
            (replay.operation.map(|n| n.0), replay.exit_code()),
            (Some(1), 6),
            "{point}"
        );
        assert!(!replay.attempted_now);
        assert_eq!(
            fake.submissions().unwrap(),
            submitted,
            "{point}: no resubmission"
        );
    }
}
