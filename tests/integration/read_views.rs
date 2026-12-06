//! The read path's other views on the fake network: an episode closed as far
//! as the lease vouches and the next one opened, with the descriptor on the
//! newest unit only and `thread` showing the whole stream; `config-show` and
//! `config-sources`; a receipt in `attention` that asks for no one; and a full
//! record quota and a thread with no parent room failing the source
//! (§AR-overview.4.1, §AR-rpc.2.1, §AR-rpc.2.4, §AR-rpc.2, §AR-forge.5,
//! §AR-store.5).

use std::time::{Duration, Instant};

use akoe_model::{GapId, Interval, SealReason};
use akoe_rpc::answer_read::AttentionWhat;
use akoe_rpc::request::{
    AttentionRequest, ConfigShowRequest, ConfigSourcesRequest, MessagesRequest, ThreadRequest,
};
use akoe_rpc::{ClientError, ErrorCode};
use akoe_store::Store;
use akoe_testkit::Akoed;
use serde_json::json;

use crate::script::{chat, direct, send, step};

const MAIN: &str = r#"accounts = ["wa-me"]

[identities]
whatsapp = ["+15550100"]
"#;

const ANA: &str = "15550142@s.whatsapp.net";

fn wa_me(extra: &str) -> String {
    format!(
        r#"network = "whatsapp"
identity = "+15550100"
{extra}
[attention]
"whatsapp:120363000000000010@g.us" = "all"
"whatsapp:120363000000000011@g.us" = "addressed"

[[scope]]
provider = "wa-me"
selection = "both"
"#
    )
}

fn daemon(extra: &str) -> (Akoed, akoe_testkit::FakeAccount) {
    let d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("wa-me", &wa_me(extra))]).unwrap();
    let fake = d.fake("wa-me").unwrap();
    send(&fake, json!({"do": "keep-open", "open": true}));
    (d, fake)
}

fn messages(d: &Akoed) -> Result<akoe_rpc::answer_read::MessagesAnswer, ClientError> {
    d.client().call(MessagesRequest {
        account: "wa-me".parse().unwrap(),
        scope: "all".parse().unwrap(),
    })
}

/// Polls `messages` until `done` holds of its answer, or its error.
fn until<T>(
    d: &Akoed,
    done: impl Fn(&Result<akoe_rpc::answer_read::MessagesAnswer, ClientError>) -> Option<T>,
) -> T {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let r = messages(d);
        if let Some(t) = done(&r) {
            return t;
        }
        assert!(Instant::now() < end, "never: {r:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_episode_closes_as_far_as_the_lease_vouches_and_the_next_opens() {
    // §AR-overview.4.1: the close is judged up to the committed frontier.
    let (mut d, fake) = daemon("");
    send(&fake, step(json!({"kind": "answer"})));
    let ana = chat(
        "m1",
        "+15550142",
        "Ana",
        "2026-12-01T08:00:00Z",
        "Check the date?",
    );
    send(
        &fake,
        step(json!({"kind": "deliver", "venue": direct(ANA), "message": ana})),
    );
    let mine = chat(
        "m2",
        "+15550100",
        "Owner",
        "2026-12-01T08:05:00Z",
        "I will check tomorrow",
    );
    send(
        &fake,
        step(json!({"kind": "own-sent", "venue": direct(ANA), "message": mine})),
    );
    send(&fake, step(json!({"kind": "catch-up"})));
    let later = chat(
        "m3",
        "+15550142",
        "Ana",
        "2026-12-03T09:00:00Z",
        "So, did you check?",
    );
    send(
        &fake,
        step(json!({"kind": "deliver", "venue": direct(ANA), "message": later})),
    );
    d.start().unwrap();
    let answer = until(&d, |r| {
        r.as_ref().ok().filter(|a| a.units.len() == 2).cloned()
    });
    let (first, second) = (&answer.units[0], &answer.units[1]);
    assert_eq!(first.id.to_string(), format!("{ANA}~1"));
    assert_eq!(first.messages.len(), 2);
    assert!(first.reply.is_none(), "an older unit is copy-only");
    assert_eq!(second.id.to_string(), format!("{ANA}~2"));
    assert_eq!(second.title, "Ana: So, did you check?");
    assert_eq!(second.messages.len(), 1, "no message of ~1 before it");
    assert!(second.reply.is_some());
    let thread = d
        .client()
        .call(ThreadRequest {
            account: "wa-me".parse().unwrap(),
            conversation: format!("{ANA}~2").parse().unwrap(),
        })
        .unwrap();
    assert_eq!(thread.units.len(), 2, "the whole stream");
    let seal = thread.units[0].seal.expect("~1 sealed");
    assert_eq!(seal.reason, SealReason::Closed);
    assert!(thread.units[1].seal.is_none());
}

#[test]
fn a_thread_with_no_parent_room_fails_a_scope_that_reads_a_room_addressed() {
    // §AR-overview.4.1: a scope that cannot say what it leaves out does not answer.
    let (mut d, fake) = daemon("");
    send(&fake, step(json!({"kind": "answer"})));
    send(&fake, step(json!({"kind": "catch-up"})));
    let venue = json!({"kind": "thread", "id": "t1", "parent_unknown": true});
    let m = chat(
        "t1",
        "+15550143",
        "Bo",
        "2026-12-01T08:00:00Z",
        "Thread start",
    );
    send(
        &fake,
        step(json!({"kind": "deliver", "venue": venue, "message": m})),
    );
    d.start().unwrap();
    let e = until(&d, |r| match r {
        Err(ClientError::Rpc(e)) if e.message.contains("parent room") => Some(e.clone()),
        _ => None,
    });
    assert_eq!(e.code, ErrorCode::CannotVouch);
    let shown = d.client().call(ConfigShowRequest {}).unwrap();
    let unsupported: Vec<String> = shown.accounts[0]
        .unsupported_threads
        .iter()
        .map(|t| t.to_string())
        .collect();
    assert_eq!(unsupported, ["t1"]);
}

#[test]
fn a_full_record_quota_fails_the_source() {
    // §AR-store.5: the source fails as a whole, naming the quota.
    let (mut d, _fake) = daemon("quota = \"1 KiB\"\n");
    d.start().unwrap();
    match messages(&d) {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::CannotVouch);
            assert_eq!(e.message, "record quota 1024 bytes reached");
        }
        other => panic!("answered: {other:?}"),
    }
}

#[test]
fn config_views_state_scope_rooms_gaps_and_what_the_network_cannot_report() {
    // §AR-rpc.2: config-show per account; §AR-forge.5: config-sources' rooms seen.
    let (mut d, fake) = daemon("");
    send(&fake, step(json!({"kind": "answer"})));
    send(&fake, step(json!({"kind": "catch-up"})));
    let room = json!({"kind": "stream", "id": "120363000000000011@g.us", "room": "whatsapp:120363000000000011@g.us"});
    let m = chat("g1", "+15550143", "Bo", "2026-12-01T08:00:00Z", "Lunch?");
    send(
        &fake,
        step(json!({"kind": "deliver", "venue": room, "message": m})),
    );
    {
        let mut store = Store::open(&d.store_path("wa-me")).unwrap();
        let tx = store.begin().unwrap();
        let interval = Interval {
            from: "2026-12-01T08:00:00Z".parse().unwrap(),
            to: "2026-12-01T11:00:00Z".parse().unwrap(),
        };
        let at = "2026-12-02T08:00:00Z".parse().unwrap();
        let gap = tx.add_gap(interval, at).unwrap();
        tx.ack_gap(gap, 1000, at, None).unwrap();
        tx.commit().unwrap();
    }
    d.start().unwrap();
    until(&d, |r| r.as_ref().ok().map(|_| ()));
    let shown = d.client().call(ConfigShowRequest {}).unwrap();
    let wa = &shown.accounts[0];
    assert_eq!(wa.scopes.len(), 1);
    assert!(wa.replies);
    assert_eq!(wa.acknowledged_gaps.len(), 1);
    assert_eq!(wa.acknowledged_gaps[0].id, GapId(1));
    let rooms: Vec<(String, String)> = wa
        .rooms_seen
        .iter()
        .map(|r| (r.room.to_string(), format!("{:?}", r.mode)))
        .collect();
    assert_eq!(
        rooms,
        [(
            "whatsapp:120363000000000011@g.us".to_owned(),
            "Addressed".to_owned()
        )]
    );
    let sources = d.client().call(ConfigSourcesRequest {}).unwrap();
    assert_eq!(sources.sources.len(), 1);
    assert_eq!(sources.rooms_seen.len(), 1);
    assert_eq!(sources.rooms_seen[0].accounts[0].as_str(), "wa-me");
    // An acknowledged gap with no receipt asks for no one; nothing is listed.
    let attention = d.client().call(AttentionRequest {}).unwrap();
    assert!(attention.items.is_empty(), "{attention:?}");
    assert!(attention.changed_at.is_some());
}

#[test]
fn a_receipt_is_listed_for_its_period_and_never_asks() {
    // §AR-rpc.2.4: a receipt keeps the row present without asking.
    let (mut d, _fake) = daemon("");
    {
        let mut store = Store::open(&d.store_path("wa-me")).unwrap();
        let tx = store.begin().unwrap();
        let interval = Interval {
            from: "2026-12-01T08:00:00Z".parse().unwrap(),
            to: "2026-12-01T11:00:00Z".parse().unwrap(),
        };
        let at = akoe_daemon::clock::wall_now();
        let gap = tx.add_gap(interval, at).unwrap();
        tx.ack_gap(gap, 1000, at, Some(7)).unwrap();
        tx.commit().unwrap();
    }
    d.start().unwrap();
    let attention = d.client().call(AttentionRequest {}).unwrap();
    assert_eq!(attention.items.len(), 1);
    assert!(!attention.items[0].asks);
    assert!(!attention.needs_response());
    assert!(matches!(
        attention.items[0].what,
        AttentionWhat::Receipt { .. }
    ));
}
