//! A fake account steered through its directory, as an end-to-end test steers
//! one inside `akoed`: commands in, records out (§AR-testing.4).

use std::path::Path;
use std::time::Duration;

use super::{now, reply, scope};
use akoe_model::{Network, Outcome};
use akoe_net::lease::MonoTime;
use akoe_net::sink::{KeeperEvent, event_channel};
use akoe_net_fake::control::{
    self, Command, FaultPoint, FileConversation, FileStep, FileVenue, Record,
};
use akoe_net_fake::{Clock, FakeNetwork, MemoryCache, fixture};

fn send(dir: &Path, command: Command) {
    control::send(dir, &command).unwrap();
}

fn submissions(dir: &Path) -> Vec<bool> {
    control::records(dir)
        .unwrap()
        .into_iter()
        .filter_map(|r| match r {
            Record::Submission { reached, .. } => Some(reached),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn appended_commands_are_applied_in_order_and_submissions_are_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNetwork::mail(now());
    net.follow(dir.path());
    send(
        dir.path(),
        Command::Fault {
            point: FaultPoint::Unreachable,
        },
    );
    send(
        dir.path(),
        Command::Fault {
            point: FaultPoint::Reset,
        },
    );
    let mut sender = net.adapter_set().sender.unwrap();
    let frozen = sender.render(&reply(7)).unwrap();
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Rejected);
    send(dir.path(), Command::Accept { network_id: None });
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Unknown);
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Accepted);
    assert_eq!(submissions(dir.path()), vec![false, true, true]);
}

#[tokio::test]
async fn a_malformed_line_is_skipped_and_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNetwork::mail(now());
    net.follow(dir.path());
    let commands = dir.path().join(control::COMMANDS);
    std::fs::write(&commands, "{\"do\":\"no-such-command\"}\n").unwrap();
    let bad_room = Command::Mailbox {
        conversation: FileConversation {
            venue: FileVenue::Stream {
                id: "15550142@s.whatsapp.net".parse().unwrap(),
                room: Some("not a room".into()),
                name: None,
            },
            messages: vec![],
            reactions: vec![],
            revisions: vec![],
            tombstones: vec![],
        },
    };
    send(dir.path(), bad_room);
    let mut reader = net.adapter_set().reader.unwrap();
    let read = reader.observe(&scope(), &mut MemoryCache::default()).await;
    assert!(read.unwrap().conversations.is_empty());
    let records = control::records(dir.path()).unwrap();
    assert_eq!(
        records,
        vec![
            Record::Malformed { line: 1 },
            Record::Malformed { line: 2 },
            Record::Read
        ]
    );
}

#[tokio::test]
async fn a_hung_attempt_ends_on_a_release_appended_later() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNetwork::mail(now());
    net.follow(dir.path());
    send(dir.path(), Command::Hang);
    let mut sender = net.adapter_set().sender.unwrap();
    let frozen = sender.render(&reply(10)).unwrap();
    let attempt = tokio::spawn(async move { sender.attempt(&frozen).await });
    while submissions(dir.path()).is_empty() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(!attempt.is_finished());
    send(
        dir.path(),
        Command::Release {
            outcome: Outcome::Unknown,
            network_id: None,
        },
    );
    assert_eq!(attempt.await.unwrap().outcome(), Outcome::Unknown);
}

#[tokio::test]
async fn releases_appended_before_their_calls_are_kept_for_them_in_order() {
    // §AR-testing.4.1: each release goes to its kind's held calls as they come, kept until then.
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNetwork::mail(now());
    net.follow(dir.path());
    let id: akoe_model::NativeId = "<o1@supplier.example.org>".parse().unwrap();
    let m = fixture::message(id.as_str(), "orders@supplier.example.org", now(), "Crates?");
    let thread = fixture::conversation(fixture::mail_thread(&[&id]), vec![m]);
    net.script().mailbox.push(thread);
    for command in [Command::HangHeaders, Command::HangHeaders, Command::Hang] {
        send(dir.path(), command);
    }
    send(dir.path(), Command::ReleaseHeaders { finished: false });
    send(dir.path(), Command::ReleaseHeaders { finished: true });
    send(
        dir.path(),
        Command::Release {
            outcome: Outcome::Accepted,
            network_id: None,
        },
    );
    // A release that was not kept would hold its call for good: fail rather than hang.
    let kept = Duration::from_secs(10);
    let mut sender = net.adapter_set().sender.unwrap();
    let first = tokio::time::timeout(kept, sender.headers_of(&id)).await;
    assert!(first.expect("the first released").is_err(), "unfinished");
    let second = tokio::time::timeout(kept, sender.headers_of(&id)).await;
    let headers = second.expect("the second released").unwrap().unwrap();
    assert_eq!(headers.message_id, Some(id), "finished");
    let frozen = sender.render(&reply(10)).unwrap();
    let attempt = tokio::time::timeout(kept, sender.attempt(&frozen)).await;
    assert_eq!(attempt.expect("released").outcome(), Outcome::Accepted);
}

#[tokio::test]
async fn a_followed_keeper_plays_appended_steps_and_records_its_acks() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNetwork::for_network(Network::WhatsApp, now());
    net.follow(dir.path());
    net.script().clock = Clock::Real(|| MonoTime(Duration::from_secs(5)));
    let m = fixture::message("<wa.1@example.org>", "15550142@s.whatsapp.net", now(), "Hi");
    let venue = FileVenue::Stream {
        id: "15550142@s.whatsapp.net".parse().unwrap(),
        room: None,
        name: None,
    };
    for step in [
        FileStep::CatchUp,
        FileStep::Answer,
        FileStep::Deliver {
            venue,
            message: Box::new(m.clone()),
        },
        FileStep::Disconnect { why: "cut".into() },
    ] {
        send(dir.path(), Command::Step { step });
    }
    let mut keeper = net.adapter_set().keeper.unwrap();
    let (sink, mut inbox) = event_channel(4);
    let actor = tokio::spawn(async move {
        let mut events = Vec::new();
        while let Some(p) = inbox.recv().await {
            events.push(p.event.clone());
            p.committed();
        }
        events
    });
    keeper.run(sink).await;
    let events = actor.await.unwrap();
    assert!(
        matches!(events[1], KeeperEvent::Lease { at, .. } if at == MonoTime(Duration::from_secs(5)))
    );
    let records = control::records(dir.path()).unwrap();
    assert_eq!(records[0], Record::Session { connection: 1 });
    assert_eq!(
        records[1],
        Record::Ack {
            message: m.native_id
        }
    );
}

#[test]
fn each_network_gets_the_fake_of_its_shape() {
    use akoe_model::network::Shape;
    for network in Network::ALL {
        let facts = FakeNetwork::for_network(network, now())
            .script()
            .facts
            .clone();
        assert_eq!(facts.shape, network.shape(), "{network:?}");
        assert_eq!(facts.can_settle, network == Network::Mail, "{network:?}");
    }
    assert_eq!(Network::Mail.shape(), Shape::Reader);
}

#[tokio::test]
async fn a_follow_up_fails_once_when_told_and_never_submits() {
    // §AR-ledger.3: a failed follow-up is tried again, never by sending again.
    use akoe_net::send::{FollowUp, FollowUpKind};
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNetwork::mail(now());
    net.follow(dir.path());
    let line = r#"{"do": "follow-up-fails", "why": "APPEND timed out"}"#;
    std::fs::write(dir.path().join(control::COMMANDS), format!("{line}\n")).unwrap();
    let mut sender = net.adapter_set().sender.unwrap();
    let filing = FollowUp {
        operation: akoe_model::OperationNumber(7),
        kind: FollowUpKind::SentFiling {
            folder: "Sent".into(),
        },
        frozen: sender.render(&reply(7)).unwrap(),
    };
    let failed = sender.follow_up(&filing).await.unwrap_err();
    assert_eq!(failed.0, "APPEND timed out");
    assert!(sender.follow_up(&filing).await.is_ok());
    let records = control::records(dir.path()).unwrap();
    let asked = records
        .iter()
        .filter(|r| matches!(r, Record::FollowUp { .. }))
        .count();
    assert_eq!(asked, 2);
    assert!(submissions(dir.path()).is_empty());
}

#[tokio::test]
async fn a_held_follow_up_waits_for_its_release_and_then_goes_on() {
    // §AR-ledger.3: a follow-up a server never answers holds only its own pass.
    use akoe_net::send::{FollowUp, FollowUpKind};
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNetwork::mail(now());
    net.follow(dir.path());
    send(dir.path(), Command::HangFollowUp);
    let mut sender = net.adapter_set().sender.unwrap();
    let filing = FollowUp {
        operation: akoe_model::OperationNumber(7),
        kind: FollowUpKind::SentFiling {
            folder: "Sent".into(),
        },
        frozen: sender.render(&reply(7)).unwrap(),
    };
    let held = tokio::time::timeout(Duration::from_millis(100), sender.follow_up(&filing)).await;
    assert!(held.is_err(), "it waits");
    send(dir.path(), Command::HangFollowUp);
    let waiting = tokio::spawn(async move { sender.follow_up(&filing).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!waiting.is_finished());
    send(dir.path(), Command::ReleaseFollowUp);
    send(dir.path(), Command::ReleaseFollowUp);
    assert!(waiting.await.unwrap().is_ok());
}

#[tokio::test]
async fn a_followed_keeper_catches_up_to_the_position_a_step_names() {
    // §AR-networks.3: the frontier is how far the session caught up, not the clock.
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNetwork::for_network(Network::WhatsApp, now());
    net.follow(dir.path());
    let line = r#"{"do":"step","step":{"kind":"catch-up-to","position":"2026-12-01T22:00:00Z"}}"#;
    std::fs::write(dir.path().join(control::COMMANDS), format!("{line}\n")).unwrap();
    let mut keeper = net.adapter_set().keeper.unwrap();
    let (sink, mut inbox) = event_channel(4);
    let actor = tokio::spawn(async move {
        let mut events = Vec::new();
        while let Some(p) = inbox.recv().await {
            events.push(p.event.clone());
            p.committed();
        }
        events
    });
    keeper.run(sink).await;
    let events = actor.await.unwrap();
    let position = "2026-12-01T22:00:00Z".parse().unwrap();
    assert!(
        matches!(&events[..], [KeeperEvent::Frontier(f)] if f.position == position),
        "{events:?}"
    );
    assert!(
        !control::records(dir.path())
            .unwrap()
            .contains(&Record::Malformed { line: 1 })
    );
}
