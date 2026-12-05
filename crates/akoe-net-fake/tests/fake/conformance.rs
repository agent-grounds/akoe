//! The conformance kit run against the fake network, as every adapter crate
//! runs it, and against the fake with each defect, to show the kit catches
//! what it asserts (§AR-testing.3).

use super::now;
use akoe_model::Network;
use akoe_model::network::Shape;
use akoe_model::time::TimePrecision;
use akoe_net::conformance::{self, Check, Report, Verdict};
use akoe_net::facts::NetworkFacts;
use akoe_net_fake::{Defect, FakeNetwork, FakePeer};

fn verdict(report: &Report, check: Check) -> Verdict {
    report.verdict(check).expect("every check ran")
}

#[tokio::test]
async fn the_fake_mail_reader_conforms() {
    let mut peer = FakePeer::new(FakeNetwork::mail(now()));
    let report = conformance::run(&mut peer).await;
    assert!(report.ok(), "{report}");
    let skipped = [
        Check::CommitBeforeAck,
        Check::LeaseFromSession,
        Check::OtherMentionSelectsNothing,
    ];
    for check in Check::ALL {
        let v = verdict(&report, check);
        if skipped.contains(&check) {
            // A reader acknowledges nothing, holds no lease, and mail has no native mentions.
            assert!(matches!(v, Verdict::Skipped(_)), "{check:?}: {report}");
        } else {
            assert_eq!(v, Verdict::Passed, "{check:?}: {report}");
        }
    }
    // One play per point of the exchange, one follow-up after acceptance, two settles.
    let net = peer.network();
    assert_eq!(net.submissions().len(), 8);
    assert_eq!(net.reached().len(), 5);
    assert_eq!(net.script().followed_up.len(), 1);
    assert_eq!(net.script().settled.len(), 2);
}

#[tokio::test]
async fn the_fake_keeper_conforms() {
    let mut peer = FakePeer::new(FakeNetwork::keeper(Network::WhatsApp, now()));
    let report = conformance::run(&mut peer).await;
    for check in Check::ALL {
        assert_eq!(
            verdict(&report, check),
            Verdict::Passed,
            "{check:?}: {report}"
        );
    }
    assert!(peer.network().script().visible.is_empty());
}

#[tokio::test]
async fn an_account_that_cannot_send_skips_the_sending_checks() {
    let mut facts = NetworkFacts::mail(false);
    facts.can_send = false;
    let mut peer = FakePeer::new(FakeNetwork::new(facts, now()));
    let checks = [Check::OneSubmission, Check::Classification, Check::Settle];
    let report = conformance::run_checks(&mut peer, &checks).await;
    assert_eq!(report.skipped.len(), 2, "{report}");
    // A server without MOVE cannot settle, which holds as the actor's refusal.
    assert_eq!(verdict(&report, Check::Settle), Verdict::Passed);
}

/// A chat keeper whose times carry microseconds, so a rounded time shows.
fn precise_keeper() -> FakeNetwork {
    let net = FakeNetwork::keeper(Network::Signal, now());
    net.script().facts.precision = TimePrecision::Micros;
    net
}

#[tokio::test]
async fn each_defect_fails_the_check_that_asserts_it() {
    let (reader, keeper) = (Shape::Reader, Shape::Keeper);
    let cases = [
        (Defect::Resubmits, reader, Check::OneSubmission),
        (Defect::Resubmits, keeper, Check::OneSubmission),
        (Defect::Misclassifies, reader, Check::Classification),
        (Defect::MarksRead, reader, Check::NoSideEffects),
        (Defect::MarksRead, keeper, Check::NoSideEffects),
        (Defect::AcksBeforeCommit, keeper, Check::CommitBeforeAck),
        (Defect::LeaseFromProbe, keeper, Check::LeaseFromSession),
        (Defect::ReusesConnection, keeper, Check::LeaseFromSession),
        (
            Defect::DropsMentions,
            keeper,
            Check::OtherMentionSelectsNothing,
        ),
        (Defect::MarksEdits, keeper, Check::EditsAndPrecision),
        (Defect::RoundsTimes, keeper, Check::EditsAndPrecision),
        (Defect::HidesRooms, keeper, Check::Rooms),
        (Defect::SettleFlags, reader, Check::Settle),
    ];
    for (defect, shape, check) in cases {
        let net = match shape {
            Shape::Reader => FakeNetwork::mail(now()),
            Shape::Keeper => precise_keeper(),
        };
        net.script().defects.push(defect);
        let mut peer = FakePeer::new(net);
        let report = conformance::run(&mut peer).await;
        assert!(
            matches!(verdict(&report, check), Verdict::Failed(_)),
            "{defect:?} passed {check:?}: {report}"
        );
        let others = report.failed.iter().filter(|(c, _)| *c != check).count();
        assert_eq!(others, 0, "{defect:?} failed more than {check:?}: {report}");
    }
}
