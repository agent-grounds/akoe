//! The commands that read: `akoe status`, `akoe config show`, `akoe config
//! sources`, and `akoe attention`, whose envelope ephor's answer schema admits
//! (§FS-interfaces.7, §AR-forge.7, §AR-testing.6).

mod common;

use akoe_model::{GapId, Interval, Network, OperationKind, OperationNumber};
use akoe_rpc::answer_read::{
    AccountStatus, AttentionAnswer, AttentionItem, AttentionWhat, ConfigShowAnswer,
    ConfigSourcesAnswer, StatusAnswer,
};
use akoe_rpc::request::{AttentionRequest, ConfigShowRequest, ConfigSourcesRequest, StatusRequest};
use akoe_rpc::views::GapView;
use akoe_rpc::{Request, Socket};
use akoe_testkit::ephor_schema::EphorSchemas;
use akoe_testkit::stub::StubDaemon;
use common::{akoe, akoe_with, p};
use serde_json::{Value, json};

#[test]
fn the_reads_go_to_the_read_socket_and_print_for_a_person() {
    let stub = StubDaemon::start().unwrap();
    let gap = GapView {
        id: GapId(3),
        interval: Interval {
            from: p("2026-12-01T08:00:00Z"),
            to: p("2026-12-01T11:00:00Z"),
        },
        acknowledged: true,
        receipt_until: None,
    };
    stub.ok::<StatusRequest>(StatusAnswer {
        accounts: vec![AccountStatus {
            account: p("wa-me"),
            network: Network::WhatsApp,
            vouches: false,
            why_not: Some("cannot vouch: no network evidence for 121s".into()),
            gaps: vec![gap],
            record_bytes: 1024,
            quota_bytes: 1 << 30,
            unknown_operations: vec![],
            restored_from: None,
        }],
    });
    stub.ok::<ConfigShowRequest>(ConfigShowAnswer { accounts: vec![] });
    let block =
        akoe_testkit::ephor::source_block("mail-me", "/usr/bin/akoe-forge", "mail-me", "all", 60);
    stub.ok::<ConfigSourcesRequest>(ConfigSourcesAnswer {
        sources: vec![block.clone()],
        private_sources: vec!["mail-me".into()],
        fallback_sources: json!({"me": ["mail-me"]}),
        providers: json!({"me": [{"provider": "custom-status", "command": "akoe attention", "format": "answer"}]}),
        rooms_seen: vec![],
    });
    let status = akoe(&["status"], stub.path());
    assert_eq!(status.code, 0, "{status:?}");
    assert_eq!(status.json()["accounts"][0]["vouches"], false);
    assert!(status.stdout.lines().count() > 1, "indented for a person");
    assert_eq!(
        akoe(&["config", "show"], stub.path()).json(),
        json!({"accounts": []})
    );
    let sources = akoe(&["config", "sources"], stub.path());
    assert_eq!(sources.json()["sources"][0], block);
    assert_eq!(
        sources.json()["providers"]["me"][0]["command"],
        "akoe attention"
    );
    assert!(stub.received().iter().all(|r| r.socket == Socket::Read));
    assert_eq!(
        stub.requests()[2],
        Request::ConfigSources(ConfigSourcesRequest {})
    );
}

fn operation_10() -> AttentionAnswer {
    AttentionAnswer {
        items: vec![AttentionItem {
            account: p("mail-me"),
            since: p("2026-12-05T09:12:00Z"),
            resolve: "sudo -u akoe akoe resolve mail-me 10 sent|not-sent".into(),
            asks: true,
            what: AttentionWhat::Operation {
                operation: OperationNumber(10),
                kind: OperationKind::Reply,
                row: Some("mail-me:k1".into()),
            },
        }],
        changed_at: Some(p("2026-12-05T09:12:00Z")),
    }
}

fn attention(stub: &StubDaemon) -> (common::Run, Value) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("answer.json");
    let run = akoe_with(&["attention"], stub.path(), "", &[("EPHOR_ANSWER", &file)]);
    assert_eq!(
        run.code, 0,
        "never 75, which ephor reads as parked: {run:?}"
    );
    assert_eq!(run.stdout, "");
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    EphorSchemas::load().check_answer(&written).unwrap();
    (run, written)
}

#[test]
fn attention_writes_the_status_row_to_the_answer_file() {
    // §AR-forge.7's example: operation 10 is unknown; then it is resolved.
    let stub = StubDaemon::start().unwrap();
    stub.ok::<AttentionRequest>(operation_10());
    let (_, written) = attention(&stub);
    assert_eq!(written["needs_response"], true);
    let matter = &written["matters"][0];
    assert_eq!(matter["key"], "akoe:attention");
    assert_eq!(
        matter["title"],
        "Akoe: 1 needs you: mail-me operation 10 may have reached the network"
    );
    assert_eq!(matter["time"], "2026-12-05T09:12:00Z");
    assert_eq!(matter["data"]["items"][0]["row"], "mail-me:k1");
    assert!(matter.get("terminal").is_none());

    stub.ok::<AttentionRequest>(AttentionAnswer::default());
    let (_, written) = attention(&stub);
    assert_eq!(written, json!({"v": 1, "matters": []}));
    assert!(stub.received().iter().all(|r| r.socket == Socket::Read));
}

#[test]
fn attention_without_a_summons_prints_and_without_akoed_exits_69() {
    let stub = StubDaemon::start().unwrap();
    stub.ok::<AttentionRequest>(operation_10());
    let run = akoe(&["attention"], stub.path());
    assert_eq!(run.code, 0);
    EphorSchemas::load().check_answer(&run.json()).unwrap();

    let stopped = tempfile::tempdir().unwrap();
    let file = stopped.path().join("answer.json");
    let run = akoe_with(
        &["attention"],
        stopped.path(),
        "",
        &[("EPHOR_ANSWER", &file)],
    );
    assert_eq!(
        run.code, 69,
        "ephor keeps the last answer, marked stale: {run:?}"
    );
    assert!(!file.exists());
}
