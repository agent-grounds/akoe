//! The read path on a fake keeper account: each event is committed on the
//! actor before the keeper may acknowledge it, the lease is held only from the
//! receiving connection's evidence on the monotonic clock, a gap fails the
//! source and is listed for a person, and a stream is cut into episodes titled
//! from their opening message, which follows its edits (§AR-networks.2,
//! §AR-networks.3, §AR-networks.3.1, §AR-overview.4.1, §AR-rpc.2.4).

use std::time::{Duration, Instant};

use akoe_model::Reason;
use akoe_rpc::answer_read::{AttentionWhat, MessagesAnswer};
use akoe_rpc::request::{AttentionRequest, ConfigShowRequest, MessagesRequest, StatusRequest};
use akoe_rpc::{ClientError, ErrorCode, RpcError};
use akoe_testkit::{Akoed, FakeAccount};
use serde_json::json;

use crate::script::{chat, direct, send, step};

const MAIN: &str = r#"accounts = ["wa-me"]

[identities]
whatsapp = ["+15550100"]
"#;

const WA_ME: &str = r#"network = "whatsapp"
identity = "+15550100"
max_lease_age_seconds = 1

[attention]
"whatsapp:120363000000000010@g.us" = "all"

[[scope]]
provider = "wa-me"
selection = "both"
"#;

const ANA: &str = "15550142@s.whatsapp.net";
const GROUP: &str = "whatsapp:120363000000000010@g.us";

/// A daemon whose keeper session stays open and waits for steps.
fn daemon() -> (Akoed, FakeAccount) {
    let d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("wa-me", WA_ME)]).unwrap();
    let fake = d.fake("wa-me").unwrap();
    send(&fake, json!({"do": "keep-open", "open": true}));
    (d, fake)
}

fn messages(d: &Akoed) -> Result<MessagesAnswer, ClientError> {
    d.client().call(MessagesRequest {
        account: "wa-me".parse().unwrap(),
        scope: "all".parse().unwrap(),
    })
}

fn refused(d: &Akoed) -> RpcError {
    match messages(d) {
        Err(ClientError::Rpc(e)) => e,
        other => panic!("answered: {other:?}"),
    }
}

/// Waits until `messages` answers with `units` units.
fn answers(d: &Akoed, units: usize) -> MessagesAnswer {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match messages(d) {
            Ok(a) if a.units.len() == units => return a,
            other if Instant::now() > until => panic!("never answered {units}: {other:?}"),
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// The session's evidence and catch-up on its connection.
fn lease(fake: &FakeAccount) {
    send(fake, step(json!({"kind": "answer"})));
    send(fake, step(json!({"kind": "catch-up"})));
}

fn deliver(fake: &FakeAccount, venue: serde_json::Value, message: serde_json::Value) {
    send(
        fake,
        step(json!({"kind": "deliver", "venue": venue, "message": message})),
    );
}

#[test]
fn a_keeper_answers_only_while_its_lease_is_held() {
    // §AR-networks.3: granted, renewed by evidence, lost past the maximum age.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    let e = refused(&d);
    assert_eq!(e.code, ErrorCode::CannotVouch);
    assert_eq!(e.message, "cannot vouch: the session has not caught up");
    lease(&fake);
    deliver(
        &fake,
        direct(ANA),
        chat(
            "m1",
            "+15550142",
            "Ana",
            "2026-12-01T08:00:00Z",
            "Are you there?",
        ),
    );
    let answer = answers(&d, 1);
    let unit = &answer.units[0];
    assert_eq!(unit.id.to_string(), format!("{ANA}~1"));
    assert_eq!(unit.title, "Ana: Are you there?");
    assert!(unit.reasons.is_empty() && unit.room.is_none());
    assert!(unit.reply.is_some(), "the newest unit is live");
    std::thread::sleep(Duration::from_millis(2100));
    let e = refused(&d);
    assert!(
        e.message
            .starts_with("cannot vouch: no network evidence for "),
        "{e:?}"
    );
    let status = d.client().call(StatusRequest {}).unwrap();
    assert!(!status.accounts[0].vouches);
    send(&fake, step(json!({"kind": "answer"})));
    answers(&d, 1);
}

#[test]
fn a_session_that_ends_loses_the_lease_until_the_next_one_catches_up() {
    // §AR-networks.3.1: each session earns its lease on its own connection.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    lease(&fake);
    deliver(
        &fake,
        direct(ANA),
        chat("m1", "+15550142", "Ana", "2026-12-01T08:00:00Z", "Hi"),
    );
    answers(&d, 1);
    send(
        &fake,
        step(json!({"kind": "disconnect", "why": "the test cut it"})),
    );
    let until = Instant::now() + Duration::from_secs(5);
    while messages(&d).is_ok() {
        assert!(Instant::now() < until, "the lease outlived its session");
        std::thread::sleep(Duration::from_millis(20));
    }
    let e = refused(&d);
    assert!(
        e.message == "cannot vouch: the session ended"
            || e.message == "cannot vouch: the session has not caught up",
        "{e:?}"
    );
    lease(&fake);
    answers(&d, 1);
}

#[test]
fn a_gap_fails_the_source_and_asks_for_a_person() {
    // §AR-networks.3, §AR-rpc.2.4: a gap loses the lease; attention lists it.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    lease(&fake);
    let gap = json!({"kind": "gap", "from": "2026-12-01T08:00:00Z", "to": "2026-12-01T11:00:00Z"});
    send(&fake, step(gap));
    send(&fake, step(json!({"kind": "answer"})));
    let until = Instant::now() + Duration::from_secs(5);
    let e = loop {
        let e = refused(&d);
        if e.message.contains("cannot be recovered") || Instant::now() > until {
            break e;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(
        e.message,
        "messages between 2026-12-01T08:00Z and 2026-12-01T11:00Z cannot be recovered"
    );
    let attention = d.client().call(AttentionRequest {}).unwrap();
    assert_eq!(attention.items.len(), 1);
    let item = &attention.items[0];
    assert!(item.asks);
    assert_eq!(item.resolve, "sudo -u akoe akoe ack-gap wa-me 1");
    assert!(matches!(item.what, AttentionWhat::Gap { .. }));
    let shown = d.client().call(ConfigShowRequest {}).unwrap();
    assert!(
        shown.accounts[0].acknowledged_gaps.is_empty(),
        "not acknowledged"
    );
}

#[test]
fn an_episode_title_follows_its_opening_message_and_a_room_carries_reasons() {
    // §AR-overview.4.1: each message gets its unit in the transaction that records it.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    lease(&fake);
    deliver(
        &fake,
        direct(ANA),
        chat(
            "m1",
            "+15550142",
            "Ana",
            "2026-12-01T08:00:00Z",
            "€100 for the lot?",
        ),
    );
    let edit = json!({"kind": "edited", "message": "m1", "words": "€1,000 for the lot?", "at": "2026-12-01T08:01:00Z"});
    send(&fake, step(edit));
    let room =
        json!({"kind": "stream", "id": "120363000000000010@g.us", "room": GROUP, "name": "Family"});
    let mut call = chat(
        "g1",
        "+15550143",
        "Bo",
        "2026-12-01T09:00:00Z",
        "@owner coming Sunday?",
    );
    call["addressing"] = json!({"mentions": ["+15550100"]});
    deliver(&fake, room.clone(), call);
    let mine = chat("g2", "+15550100", "Owner", "2026-12-01T09:05:00Z", "Yes");
    send(
        &fake,
        step(json!({"kind": "own-sent", "venue": room, "message": mine})),
    );
    let reaction = json!({"kind": "reaction", "author": "+15550100", "on": "m1", "emoji": "👍", "added": true, "at": "2026-12-01T08:02:00Z"});
    send(&fake, step(reaction));
    send(&fake, step(json!({"kind": "answer"})));
    let until = Instant::now() + Duration::from_secs(5);
    let answer = loop {
        let a = answers(&d, 2);
        let done = a
            .units
            .iter()
            .any(|u| u.title == "Ana: €1,000 for the lot?")
            && a.units.iter().any(|u| u.messages.len() == 2)
            && a.units
                .iter()
                .flat_map(|u| &u.messages)
                .any(|m| m.reactions.as_ref().is_some_and(|r| !r.is_empty()));
        if done || Instant::now() > until {
            break a;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let dm = answer
        .units
        .iter()
        .find(|u| u.id.to_string() == format!("{ANA}~1"))
        .unwrap();
    assert_eq!(dm.title, "Ana: €1,000 for the lot?");
    let m1 = &dm.messages[0];
    assert_eq!(
        (m1.text.as_str(), m1.revision, m1.edited),
        ("€1,000 for the lot?", 2, true)
    );
    let reactions = m1.reactions.as_ref().unwrap();
    assert!(reactions[0].mine, "{reactions:?}");
    let group = answer.units.iter().find(|u| u.room.is_some()).unwrap();
    assert_eq!(group.title, "Family: @owner coming Sunday?");
    assert_eq!(group.reasons, [Reason::Mentioned, Reason::InThread]);
    send(
        &fake,
        step(json!({"kind": "deleted", "message": "m1", "at": "2026-12-01T08:03:00Z"})),
    );
    send(&fake, step(json!({"kind": "answer"})));
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let a = answers(&d, 2);
        let dm = a.units.iter().find(|u| u.room.is_none()).unwrap();
        if dm.messages[0].deleted {
            assert_eq!(dm.title, "Ana: (message deleted)");
            assert_eq!(dm.messages[0].text, "(message deleted)");
            break;
        }
        assert!(Instant::now() < until, "the deletion never landed");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The messages the fake keeper was told are in the record.
fn acks(fake: &FakeAccount) -> usize {
    let records = std::fs::read_to_string(fake.dir().join("records.jsonl")).unwrap_or_default();
    records
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|r| r["record"] == "ack")
        .count()
}

#[test]
fn a_message_received_and_not_committed_is_received_again_and_acknowledged_once() {
    // §AR-networks.2, §AR-testing.5: commit returns only after the actor committed.
    let (mut d, fake) = daemon();
    lease(&fake);
    deliver(
        &fake,
        direct(ANA),
        chat("m1", "+15550142", "Ana", "2026-12-01T08:00:00Z", "Hi"),
    );
    // The queued message can reach the kill point before the sockets are
    // bound, so the daemon is not waited on to answer: it is waited on to die.
    d.spawn(&[("AKOE_KILL_AT", "after-receive-before-commit")])
        .unwrap();
    let died = d.wait_exit(Duration::from_secs(10)).unwrap();
    assert!(died.is_some(), "akoed died at the kill point");
    let killed = "kill point reached outcome=after-receive-before-commit";
    assert!(d.log().contains(killed), "{}", d.log());
    assert_eq!(acks(&fake), 0, "nothing was acknowledged before its commit");
    d.start().unwrap();
    let answer = answers(&d, 1);
    assert_eq!(answer.units[0].messages[0].text, "Hi");
    // The acknowledgement follows the commit a read may already see.
    let until = Instant::now() + Duration::from_secs(5);
    while acks(&fake) == 0 {
        assert!(Instant::now() < until, "the commit was never acknowledged");
        std::thread::sleep(Duration::from_millis(10));
    }
    let stopped = d.stop().unwrap();
    assert!(stopped.is_some_and(|s| s.success()), "{stopped:?}");
    assert_eq!(acks(&fake), 1, "acknowledged once, and no more by the stop");
}
