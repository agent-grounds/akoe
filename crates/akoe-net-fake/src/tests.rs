//! The scripted network does what it was told and counts what it was asked
//! (§AR-testing.2, §AR-testing.3).

use super::*;
use akoe_model::payload::Payload;
use akoe_model::scope::{LabelSelection, MailScope, MailSelection, NetworkScope, ScopeVersion};
use akoe_model::{Interval, OperationKind, OperationNumber, Outcome};
use akoe_net::sink::event_channel;

fn now() -> Timestamp {
    "2026-12-05T09:00:00Z".parse().unwrap()
}

fn scope() -> Scope {
    Scope {
        name: akoe_model::ScopeName::all(),
        version: ScopeVersion(1),
        start_date: None,
        owner: vec!["owner@example.org".parse().unwrap()],
        network: NetworkScope::Mail(MailScope {
            folders: vec!["INBOX".into()],
            sent: Some("Sent".into()),
            archive: Some("Archive".into()),
            selection: MailSelection::AllDelivered,
            excluded_senders: vec![],
            labels: LabelSelection::Any,
        }),
    }
}

fn admitted() -> Admitted {
    Admitted {
        number: OperationNumber(7),
        kind: OperationKind::Reply,
        payload: Payload::Reply {
            text: "Thanks, confirmed.".into(),
        },
        from: "owner@example.org".parse().unwrap(),
        owner: vec![],
        context: None,
    }
}

#[tokio::test]
async fn one_attempt_is_one_submission_whatever_it_answers() {
    let net = FakeNetwork::mail(now());
    net.script().attempts.push_back(Attempt::Unknown {
        why: "reset after the final .".into(),
    });
    let mut set = net.adapter_set();
    let sender = set.sender.as_mut().unwrap();
    let frozen = sender.render(&admitted()).unwrap();
    assert_eq!(
        frozen.native_id.as_ref().unwrap().to_string(),
        "<fake.7.1@example.org>"
    );
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Unknown);
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Accepted);
    assert_eq!(net.submissions().len(), 2);
    assert!(set.keeper.is_none() && set.settler.is_some());
}

#[tokio::test]
async fn an_unscripted_read_observes_nothing_new() {
    let net = FakeNetwork::mail(now());
    net.script()
        .observations
        .push_back(Err(ReadFailure::incomplete("read of Sent")));
    let mut set = net.adapter_set();
    let reader = set.reader.as_mut().unwrap();
    let mut cache = MemoryCache::default();
    let failed = reader.observe(&scope(), &mut cache).await.unwrap_err();
    assert_eq!(failed.to_string(), "read of Sent did not finish");
    let quiet = reader.observe(&scope(), &mut cache).await.unwrap();
    assert!(quiet.conversations.is_empty());
    assert_eq!(quiet.completed_at, now());
}

#[tokio::test]
async fn a_keeper_commits_its_events_in_order_then_ends() {
    let mut facts = NetworkFacts::mail(false);
    facts.shape = Shape::Keeper;
    let net = FakeNetwork::new(facts, now());
    let gap = KeeperEvent::Gap(Interval {
        from: now(),
        to: now(),
    });
    net.script().keeper_events.push_back(gap.clone());
    let mut set = net.adapter_set();
    let mut keeper = set.keeper.take().unwrap();
    let (sink, mut inbox) = event_channel(1);
    let actor = tokio::spawn(async move {
        let pending = inbox.recv().await.unwrap();
        let event = pending.event.clone();
        pending.committed();
        event
    });
    assert!(matches!(
        keeper.run(sink).await,
        SessionEnd::Disconnected(_)
    ));
    assert_eq!(actor.await.unwrap(), gap);
}
