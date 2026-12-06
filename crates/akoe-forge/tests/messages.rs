//! `akoe-forge messages` prints `akoed`'s units as ephor's conversations, and
//! fails, naming the account, when the source cannot answer (§AR-forge.2,
//! §AR-forge.1).

mod common;

use akoe_model::diagnosis::CannotVouch;
use akoe_model::{ReplyDescriptor, TimePrecision, UnitKind};
use akoe_rpc::answer_read::MessagesAnswer;
use akoe_rpc::request::MessagesRequest;
use akoe_rpc::views::{MessageView, UnitView};
use akoe_rpc::{Method, NotFoundOf, Request, RpcError, Socket};
use akoe_testkit::ephor;
use akoe_testkit::stub::StubDaemon;
use common::forge;
use serde_json::json;

fn p<T: std::str::FromStr>(s: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    s.parse().unwrap()
}

fn supplier_thread() -> UnitView {
    UnitView {
        id: p("k1"),
        kind: UnitKind::Thread,
        title: "Order 12".into(),
        url: None,
        updated_at: p("2026-10-07T09:14:00Z"),
        room: None,
        reasons: vec![],
        messages: vec![MessageView {
            author: p("orders@supplier.example.org"),
            author_name: None,
            mine: false,
            when: p("2026-10-07T09:14:00Z"),
            text: "Can you confirm order 12?".into(),
            attachments: Some(vec![]),
            reactions: None,
            task: None,
            revision: 1,
            edited: false,
            deleted: false,
            operation: None,
            as_project: None,
        }],
        reply: Some(ReplyDescriptor::new(
            p("0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60"),
            akoe_model::ConversationKey(17),
            akoe_model::Generation(3),
        )),
    }
}

#[test]
fn a_unit_is_one_conversation_asked_of_the_blocks_account_and_scope() {
    let stub = StubDaemon::start().unwrap();
    stub.ok::<MessagesRequest>(MessagesAnswer {
        precision: TimePrecision::Seconds,
        units: vec![supplier_thread()],
    });
    // §FS-interfaces.1.2: the provider is ephor's name; account and scope are read.
    let block = ephor::source_block("mail-me-inbox", "/usr/bin/akoe-forge", "mail-me", "all", 60);
    let run = forge("messages", &ephor::messages(&block, ""), stub.path());
    assert_eq!(run.code, 0, "{run:?}");
    assert_eq!(
        run.json(),
        json!([{"id": "k1", "title": "Order 12", "updated_at": "2026-10-07T09:14:00Z",
            "reasons": [], "threads": [{"messages": [{"author": "orders@supplier.example.org",
            "mine": false, "when": "2026-10-07T09:14:00Z", "text": "Can you confirm order 12?",
            "attachments": [], "revision": 1, "edited": false, "deleted": false}],
            "reply": {"akoe": 1, "account": "0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60",
            "conversation": 17, "generation": 3}}]}])
    );
    let received = stub.received();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].socket, Socket::Read);
    assert_eq!(
        received[0].request,
        Some(Request::Messages(MessagesRequest {
            account: p("mail-me"),
            scope: p("all"),
        }))
    );
}

#[test]
fn a_scope_with_no_unit_answers_an_empty_list() {
    let stub = StubDaemon::start().unwrap();
    stub.ok::<MessagesRequest>(MessagesAnswer {
        precision: TimePrecision::Seconds,
        units: vec![],
    });
    let block = ephor::source_block("mail-me", "akoe-forge", "mail-me", "all", 60);
    let run = forge("messages", &ephor::messages(&block, ""), stub.path());
    assert_eq!((run.code, run.stdout.as_str()), (0, "[]\n"));
}

#[test]
fn a_source_that_cannot_vouch_fails_rather_than_answers() {
    let stub = StubDaemon::start().unwrap();
    let block = ephor::source_block("wa-me-direct", "akoe-forge", "wa-me", "direct", 60);
    stub.error::<MessagesRequest>(RpcError::cannot_vouch(&CannotVouch::NoEvidence {
        seconds: 121,
    }));
    let run = forge("messages", &ephor::messages(&block, ""), stub.path());
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        "wa-me: cannot vouch: no network evidence for 121s\n"
    );

    stub.error::<MessagesRequest>(RpcError::not_found(NotFoundOf::Account, "wa-me"));
    let run = forge("messages", &ephor::messages(&block, ""), stub.path());
    assert_eq!(
        (run.code, run.stderr.as_str()),
        (1, "wa-me: failed: no such account: wa-me\n")
    );
}

#[test]
fn a_stopped_akoed_is_unreachable_and_exits_69() {
    // §AR-forge.1's example: akoed is stopped for an upgrade.
    let stopped = tempfile::tempdir().unwrap();
    let block = ephor::source_block("mail-me", "akoe-forge", "mail-me", "all", 60);
    let run = forge("messages", &ephor::messages(&block, ""), stopped.path());
    assert_eq!(run.code, 69);
    assert_eq!(
        run.stderr,
        format!(
            "mail-me: akoed connection refused at {}/read.sock\n",
            stopped.path().display()
        )
    );
}

#[test]
fn a_defect_or_an_answer_that_cannot_be_read_exits_70() {
    let stub = StubDaemon::start().unwrap();
    let block = ephor::source_block("mail-me", "akoe-forge", "mail-me", "all", 60);
    stub.error::<MessagesRequest>(RpcError::internal("the store cannot be read"));
    stub.raw(Method::Messages, "{\"ok\": 7}");
    for _ in 0..2 {
        let run = forge("messages", &ephor::messages(&block, ""), stub.path());
        assert_eq!(run.code, 70, "{run:?}");
        assert!(run.stderr.starts_with("mail-me: "), "{run:?}");
    }
}

#[test]
fn an_akoed_that_closes_without_answering_is_unreachable_and_exits_69() {
    // §AR-forge.1: an akoed killed mid-request stopped; ephor reads it unreachable.
    let stub = StubDaemon::start().unwrap();
    let block = ephor::source_block("mail-me", "akoe-forge", "mail-me", "all", 60);
    stub.silent(Method::Messages);
    let run = forge("messages", &ephor::messages(&block, ""), stub.path());
    assert_eq!(run.code, 69, "{run:?}");
    assert_eq!(
        run.stderr.trim_end(),
        "mail-me: the connection to akoed failed: connection closed before akoed answered"
    );
}
