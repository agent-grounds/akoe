//! The fake keeper: scripted sessions commit through the sink, acknowledge a
//! message only after its commit, number a connection each, and stamp their
//! evidence with the clock the test moves (§AR-networks.3, §FS-record.3.5).

use std::time::Duration;

use super::now;
use akoe_model::{Interval, Network};
use akoe_net::lease::{ConnectionId, Frontier, Lease, LeaseStatus, MaxLeaseAge, MonoTime};
use akoe_net::sink::{CommitError, EventInbox, KeeperEvent, SessionEnd, event_channel};
use akoe_net_fake::{FakeNetwork, KeeperStep, fixture, hold};

fn keeper() -> FakeNetwork {
    FakeNetwork::keeper(Network::WhatsApp, now())
}

fn deliver(n: u32) -> KeeperStep {
    let id = format!("<wa.{n}@example.org>");
    KeeperStep::Deliver {
        venue: fixture::direct("15550142@s.whatsapp.net"),
        message: fixture::message(
            &id,
            "15550142@s.whatsapp.net",
            now(),
            "Are you free Sunday?",
        ),
    }
}

/// Commits every event, asserting the network has not acknowledged a message
/// before its commit, and returns the events.
async fn actor(net: FakeNetwork, mut inbox: EventInbox) -> Vec<KeeperEvent> {
    let mut seen = Vec::new();
    while let Some(pending) = inbox.recv().await {
        if let KeeperEvent::Received { message, .. } = &pending.event {
            assert!(!net.acked().contains(&message.native_id));
        }
        seen.push(pending.event.clone());
        pending.committed();
    }
    seen
}

async fn session(net: &FakeNetwork) -> (SessionEnd, Vec<KeeperEvent>) {
    let mut keeper = net.adapter_set().keeper.unwrap();
    let (sink, inbox) = event_channel(4);
    let actor = tokio::spawn(actor(net.clone(), inbox));
    let end = keeper.run(sink).await;
    (end, actor.await.unwrap())
}

#[tokio::test]
async fn raw_events_are_committed_in_order_then_the_session_ends() {
    let net = keeper();
    let gap = KeeperEvent::Gap(Interval {
        from: now(),
        to: now(),
    });
    net.script().keeper_events.push_back(gap.clone());
    let (end, events) = session(&net).await;
    assert_eq!(end, SessionEnd::Disconnected("the script ended".into()));
    assert_eq!(events, vec![gap]);
}

#[tokio::test]
async fn a_session_earns_the_lease_and_acknowledges_after_commit() {
    let net = keeper();
    for step in [KeeperStep::CatchUp, KeeperStep::Answer, deliver(1)] {
        net.step(step);
    }
    net.step(KeeperStep::Advance(Duration::from_secs(60)));
    net.step(KeeperStep::Answer);
    net.step(KeeperStep::Disconnect(
        "the peer closed the connection".into(),
    ));
    let (end, events) = session(&net).await;
    assert!(matches!(end, SessionEnd::Disconnected(_)));
    let c = ConnectionId(1);
    assert_eq!(
        events[..2],
        [
            KeeperEvent::Frontier(Frontier {
                connection: c,
                position: now()
            }),
            KeeperEvent::Lease {
                connection: c,
                at: MonoTime(Duration::ZERO)
            },
        ]
    );
    assert_eq!(
        events[3],
        KeeperEvent::Lease {
            connection: c,
            at: MonoTime(Duration::from_secs(60))
        }
    );
    assert_eq!(net.acked(), vec!["<wa.1@example.org>".parse().unwrap()]);
    assert_eq!(net.script().now, now().plus(Duration::from_secs(60)));
}

#[tokio::test]
async fn each_session_numbers_its_own_connection_and_a_probe_is_no_evidence() {
    // §FS-record.3.7's example: a 60 s exchange, so 120 s; the probe keeps nothing alive.
    let net = keeper();
    let mut lease = Lease::new(MaxLeaseAge::twice(Duration::from_secs(60)));
    for _ in 0..2 {
        for step in [KeeperStep::CatchUp, KeeperStep::Answer, KeeperStep::Probe] {
            net.step(step);
        }
        net.step(KeeperStep::Disconnect("cut".into()));
    }
    let (_, first) = session(&net).await;
    net.advance(Duration::from_secs(121));
    let (_, second) = session(&net).await;
    assert_eq!(first.len(), 2);
    lease.connected(ConnectionId(2));
    for e in &second {
        match e {
            KeeperEvent::Frontier(f) => lease.frontier(*f),
            KeeperEvent::Lease { connection, at } => lease.evidence(*connection, *at),
            _ => unreachable!(),
        }
    }
    assert!(matches!(lease.status(net.mono()), LeaseStatus::Held(f) if f.connection.0 == 2));
    assert_eq!(net.script().sessions, 2);
}

#[tokio::test]
async fn a_refused_commit_ends_the_session_unacknowledged() {
    let net = keeper();
    net.step(deliver(1));
    net.step(deliver(2));
    let mut keeper = net.adapter_set().keeper.unwrap();
    let (sink, mut inbox) = event_channel(4);
    let actor = tokio::spawn(async move {
        let refused = CommitError::Refused("the record quota is full".into());
        inbox.recv().await.unwrap().refused(refused);
    });
    let end = keeper.run(sink).await;
    actor.await.unwrap();
    assert!(matches!(end, SessionEnd::CommitRefused(_)));
    assert!(net.acked().is_empty());
    assert_eq!(net.script().keeper_steps.len(), 1);
}

#[tokio::test]
async fn a_paused_or_open_session_waits_for_the_test() {
    let net = keeper();
    let (h, release) = hold();
    net.step(KeeperStep::Pause(h));
    net.script().keep_open = true;
    let mut keeper = net.adapter_set().keeper.unwrap();
    let (sink, inbox) = event_channel(4);
    let actor = tokio::spawn(actor(net.clone(), inbox));
    let run = tokio::spawn(async move { keeper.run(sink).await });
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert!(!run.is_finished());
    net.step(deliver(1));
    release.go();
    while net.acked().is_empty() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    net.step(KeeperStep::Disconnect("done".into()));
    assert_eq!(run.await.unwrap(), SessionEnd::Disconnected("done".into()));
    assert_eq!(actor.await.unwrap().len(), 1);
}
