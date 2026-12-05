//! The conformance kit run against the fake network, as every adapter crate
//! runs it, and against the fake with each defect, to show the kit catches
//! what it asserts (§AR-testing.3).

use super::now;
use akoe_model::Network;
use akoe_model::network::Shape;
use akoe_net::conformance::{self, Check, Verdict};
use akoe_net::facts::NetworkFacts;
use akoe_net_fake::{Defect, FakeNetwork, FakePeer};

const FIRST_FIVE: [Check; 5] = [
    Check::OneSubmission,
    Check::Classification,
    Check::NoSideEffects,
    Check::CommitBeforeAck,
    Check::LeaseFromSession,
];

fn passed(report: &conformance::Report, check: Check) -> bool {
    report.verdict(check) == Some(Verdict::Passed)
}

#[tokio::test]
async fn the_fake_mail_reader_conforms() {
    let mut peer = FakePeer::new(FakeNetwork::mail(now()));
    let report = conformance::run(&mut peer).await;
    assert!(report.ok(), "{report}");
    for check in [
        Check::OneSubmission,
        Check::Classification,
        Check::NoSideEffects,
    ] {
        assert!(passed(&report, check), "{check:?}: {report}");
    }
    // A reader acknowledges nothing and holds no lease.
    assert!(matches!(
        report.verdict(Check::CommitBeforeAck),
        Some(Verdict::Skipped(_))
    ));
    assert!(matches!(
        report.verdict(Check::LeaseFromSession),
        Some(Verdict::Skipped(_))
    ));
    // One play per point of the exchange, and one follow-up after acceptance.
    let net = peer.network();
    assert_eq!(net.submissions().len(), 8);
    assert_eq!(net.reached().len(), 5);
    assert_eq!(net.script().followed_up.len(), 1);
}

#[tokio::test]
async fn the_fake_keeper_conforms() {
    let mut peer = FakePeer::new(FakeNetwork::keeper(Network::WhatsApp, now()));
    let report = conformance::run(&mut peer).await;
    assert!(report.ok(), "{report}");
    for check in FIRST_FIVE {
        assert!(passed(&report, check), "{check:?}: {report}");
    }
    assert!(peer.network().script().visible.is_empty());
}

#[tokio::test]
async fn an_account_that_cannot_send_skips_the_sending_checks() {
    let mut facts = NetworkFacts::mail(false);
    facts.can_send = false;
    let mut peer = FakePeer::new(FakeNetwork::new(facts, now()));
    let report = conformance::run_checks(&mut peer, &FIRST_FIVE[..2]).await;
    assert_eq!(report.skipped.len(), 2, "{report}");
    assert!(report.ok());
}

#[tokio::test]
async fn each_defect_fails_the_check_that_asserts_it() {
    let (reader, keeper) = (Shape::Reader, Shape::Keeper);
    let cases = [
        (Defect::Resubmits, reader, Check::OneSubmission),
        (Defect::Misclassifies, reader, Check::Classification),
        (Defect::MarksRead, reader, Check::NoSideEffects),
        (Defect::MarksRead, keeper, Check::NoSideEffects),
        (Defect::AcksBeforeCommit, keeper, Check::CommitBeforeAck),
        (Defect::LeaseFromProbe, keeper, Check::LeaseFromSession),
        (Defect::ReusesConnection, keeper, Check::LeaseFromSession),
        (Defect::Resubmits, keeper, Check::OneSubmission),
    ];
    for (defect, shape, check) in cases {
        let net = match shape {
            Shape::Reader => FakeNetwork::mail(now()),
            Shape::Keeper => FakeNetwork::keeper(Network::Signal, now()),
        };
        net.script().defects.push(defect);
        let mut peer = FakePeer::new(net);
        let report = conformance::run_checks(&mut peer, &FIRST_FIVE).await;
        assert!(
            matches!(report.verdict(check), Some(Verdict::Failed(_))),
            "{defect:?} passed {check:?}: {report}"
        );
        let others = report.failed.iter().filter(|(c, _)| *c != check).count();
        assert_eq!(others, 0, "{defect:?} failed more than {check:?}: {report}");
    }
}

#[tokio::test]
async fn the_checks_not_yet_in_the_kit_say_so() {
    let mut peer = FakePeer::new(FakeNetwork::mail(now()));
    let report = conformance::run_checks(&mut peer, &[Check::Rooms, Check::Settle]).await;
    assert!(report.ok());
    assert_eq!(report.skipped.len(), 2);
}
