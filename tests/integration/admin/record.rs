//! `resolve`, `ack-gap` and `reset-identity` through `akoed`, each recorded
//! on the account's record with the caller's uid where it keeps one
//! (§AR-ledger.6, §AR-ledger.6.1, §AR-store.2, §AR-rpc.2.5, §AR-overview.2).

use std::os::unix::fs::MetadataExt;
use std::time::Duration;

use akoe_model::{Finding, OperationState};
use akoe_rpc::request::StatusRequest;
use akoe_store::Store;

use super::{daemon, json, leave_attempting, ran, seed_gap, seed_thread, store};

#[test]
fn resolve_records_one_finding_and_refuses_another() {
    // §AR-ledger.6.1: the same finding again is done; another is refused.
    let mut d = daemon();
    let (key, _) = seed_thread(&d);
    let n = leave_attempting(&d, key);
    d.start().unwrap();
    let number = n.0.to_string();
    let resolve = |finding: &str| {
        ran(&d
            .akoe(&["resolve", "mail-me", &number, finding], None)
            .unwrap())
    };
    let (code, out, err) = resolve("sent");
    assert_eq!((code, out.trim()), (0, "{}"), "{err}");
    let status = d.client().call(StatusRequest {}).unwrap();
    assert!(status.accounts[0].unknown_operations.is_empty());
    assert_eq!(resolve("sent").0, 0, "the same finding again is done");
    let (code, _, err) = resolve("not-sent");
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("already found sent"), "{err}");
    let (code, _, err) = ran(&d.akoe(&["resolve", "mail-me", "99", "sent"], None).unwrap());
    assert_eq!(code, 5, "{err}");
    d.stop().unwrap();
    let op = store(&d, "mail-me")
        .read()
        .unwrap()
        .operation(n)
        .unwrap()
        .unwrap();
    assert_eq!(
        op.state,
        OperationState::Unknown,
        "the outcome stays unknown"
    );
    let finding = op.finding.expect("a finding");
    assert_eq!(finding.finding, Finding::Sent);
    let me = std::fs::metadata(d.home()).unwrap().uid();
    assert_eq!(finding.by_uid, me, "the caller's uid, from the socket");
    let logged = format!("resolved account=mail-me op={} outcome=sent", n.0);
    assert_eq!(d.log().matches(&logged).count(), 1, "{}", d.log());
}

#[test]
fn ack_gap_records_the_interval_for_good_with_its_receipt() {
    // §AR-rpc.2.5: the receipt's period is a whole number of days.
    let mut d = daemon();
    let gap = seed_gap(&d);
    d.start().unwrap();
    let status = d.client().call(StatusRequest {}).unwrap();
    assert!(!status.accounts[0].gaps[0].acknowledged);
    let id = gap.0.to_string();
    let out = d
        .akoe(&["ack-gap", "mail-me", &id, "--receipt", "7"], None)
        .unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    let status = d.client().call(StatusRequest {}).unwrap();
    let listed = &status.accounts[0].gaps[0];
    assert!(listed.acknowledged);
    let until = listed.receipt_until.expect("a receipt");
    let acked = std::time::SystemTime::now();
    let week = Duration::from_secs(7 * 86_400);
    let until_unix = Duration::from_nanos(until.unix_nanos() as u64);
    let now_unix = acked.duration_since(std::time::UNIX_EPOCH).unwrap();
    assert!(
        until_unix <= now_unix + week && until_unix + Duration::from_secs(60) > now_unix + week
    );
    let (code, _, err) = ran(&d.akoe(&["ack-gap", "mail-me", &id], None).unwrap());
    assert_eq!(code, 2, "acknowledged already: {err}");
    assert!(err.contains("was acknowledged at"), "{err}");
    let (code, _, err) = ran(&d.akoe(&["ack-gap", "mail-me", "9"], None).unwrap());
    assert_eq!(code, 2, "{err}");
    d.stop().unwrap();
    let kept = store(&d, "mail-me")
        .read()
        .unwrap()
        .gap(gap)
        .unwrap()
        .unwrap();
    assert!(kept.acknowledged.is_some(), "kept for good");
}

#[test]
fn ack_gap_refuses_a_receipt_longer_than_ten_years_and_acknowledges_nothing() {
    // §AR-rpc.2.5: a receipt's period is at most 3650 days; a longer one is refused.
    let mut d = daemon();
    let gap = seed_gap(&d);
    d.start().unwrap();
    let id = gap.0.to_string();
    for days in ["3651", "3000000"] {
        let (code, _, err) = ran(&d
            .akoe(&["ack-gap", "mail-me", &id, "--receipt", days], None)
            .unwrap());
        assert_eq!(code, 2, "{days}: {err}");
        assert_eq!(
            err.trim_end(),
            "mail-me: refused: a receipt is listed for at most 3650 days; nothing acknowledged"
        );
        let status = d.client().call(StatusRequest {}).unwrap();
        assert!(!status.accounts[0].gaps[0].acknowledged, "{days}");
    }
    let out = d
        .akoe(&["ack-gap", "mail-me", &id, "--receipt", "3650"], None)
        .unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    let status = d.client().call(StatusRequest {}).unwrap();
    assert!(status.accounts[0].gaps[0].acknowledged);
}

#[test]
fn reset_identity_moves_every_issued_id_and_keeps_the_ledger() {
    // §AR-store.2: a reported issued id is its key and the epoch.
    let mut d = daemon();
    let (key, k1) = seed_thread(&d);
    let n = leave_attempting(&d, key);
    d.start().unwrap();
    let out = d
        .akoe(&["reset-identity", "mail-me"], Some("mail-me\n"))
        .unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    assert_eq!(json(&out)["epoch"], 2);
    let (code, _, err) = ran(&d
        .akoe(&["reset-identity", "mail-me"], Some("mail\n"))
        .unwrap());
    assert_eq!(code, 2, "not typed again: {err}");
    d.stop().unwrap();
    let mut store = Store::open(&d.store_path("mail-me")).unwrap();
    let tx = store.read().unwrap();
    assert_eq!(tx.epoch().unwrap().get(), 2);
    let reported = tx.units().unwrap()[0].reported.clone();
    assert_eq!(
        reported.as_str(),
        format!("{k1}b"),
        "the second epoch's spelling"
    );
    assert!(tx.operation(n).unwrap().is_some(), "the ledger is kept");
}
