//! `akoe-forge reply` answers every result Akoe can give as a typed outcome
//! with exit 0, and fails only when Akoe could not answer at all
//! (§AR-forge.3, §AR-rpc.3).

mod common;

use akoe_model::diagnosis::{Refusal, StaleCause, UnknownNote};
use akoe_model::{OperationNumber, Outcome};
use akoe_rpc::answer_send::ReplyAnswer;
use akoe_rpc::request::ReplyRequest;
use akoe_rpc::{NotFoundOf, Request, RpcError, Socket};
use akoe_testkit::ephor;
use akoe_testkit::stub::StubDaemon;
use common::forge;
use serde_json::{Value, json};

fn descriptor() -> Value {
    json!({"akoe": 1, "account": "0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60",
        "conversation": 17, "generation": 3})
}

fn block(account: &str) -> Value {
    ephor::source_block(account, "/usr/bin/akoe-forge", account, "all", 60)
}

fn reply(stub: &StubDaemon, account: &str) -> common::Run {
    let request = ephor::reply(&block(account), "", &descriptor(), "Thanks, confirmed.");
    forge("reply", &request, stub.path())
}

#[test]
fn accepted_carries_the_descriptor_verbatim_on_the_send_socket() {
    let stub = StubDaemon::start().unwrap();
    stub.ok::<ReplyRequest>(ReplyAnswer {
        outcome: Outcome::Accepted,
        operation: Some(OperationNumber(7)),
        note: None,
    });
    let run = reply(&stub, "mail-me");
    assert_eq!((run.code, run.json()), (0, json!({"status": "accepted"})));
    let received = stub.received();
    assert_eq!(received[0].socket, Socket::Send);
    assert_eq!(
        received[0].request,
        Some(Request::Reply(ReplyRequest {
            account: "mail-me".parse().unwrap(),
            target: descriptor(),
            text: "Thanks, confirmed.".into(),
        }))
    );
}

#[test]
fn unknown_names_the_operation_or_the_restored_copy() {
    // §AR-forge.3's first example: the SMTP session times out after the final dot.
    let stub = StubDaemon::start().unwrap();
    stub.ok::<ReplyRequest>(ReplyAnswer {
        outcome: Outcome::Unknown,
        operation: Some(OperationNumber(10)),
        note: Some(UnknownNote::Operation(OperationNumber(10)).to_string()),
    });
    let run = reply(&stub, "mail-me");
    assert_eq!(
        (run.code, run.json()),
        (
            0,
            json!({"status": "unknown", "note": "mail-me: operation 10 may have reached the network; resolve it with akoe resolve"})
        )
    );
    let restored = UnknownNote::Restored {
        account: "mail-me".parse().unwrap(),
        copy: "2026-12-01".parse().unwrap(),
    };
    stub.ok::<ReplyRequest>(ReplyAnswer {
        outcome: Outcome::Unknown,
        operation: None,
        note: Some(restored.to_string()),
    });
    let run = reply(&stub, "mail-me");
    assert_eq!(run.code, 0);
    assert_eq!(
        run.json()["note"],
        "mail-me: restored from a copy of 2026-12-01; this reply may have gone out after the \
         copy; check what was sent since and run akoe release-restore mail-me"
    );
}

#[test]
fn every_definite_non_delivery_is_refused_with_exit_0() {
    let stub = StubDaemon::start().unwrap();
    let stale = Refusal::Stale(StaleCause::Message {
        author: "orders@supplier.example.org".parse().unwrap(),
        unit: None,
        at: "2026-10-07T10:02:00Z".parse().unwrap(),
        words: Some("€1,000".into()),
    });
    let blocked = Refusal::Blocked {
        operation: OperationNumber(10),
        attempting: false,
    };
    let cases = [
        RpcError::refusal(&stale),
        RpcError::refusal(&blocked),
        RpcError::refusal(&Refusal::CannotSend),
        RpcError::refusal(&Refusal::CannotVouchNewest),
        RpcError::refusal(&Refusal::UnknownVersion(2)),
        RpcError::refusal(&Refusal::OtherAccount),
        RpcError::rejected(
            OperationNumber(12),
            "operation 12 was rejected: 550 no such user",
        ),
        RpcError::not_found(NotFoundOf::Conversation, 17),
    ];
    for e in &cases {
        stub.error::<ReplyRequest>(e.clone());
        let run = reply(&stub, "mail-me");
        assert_eq!(run.code, 0, "{run:?}");
        assert_eq!(
            run.json(),
            json!({"status": "refused", "note": format!("mail-me: {}; nothing sent", e.message)})
        );
    }
    // §FS-interfaces.3.2's example, word for word.
    stub.error::<ReplyRequest>(RpcError::refusal(&stale));
    assert_eq!(
        reply(&stub, "mail-me").json()["note"],
        "mail-me: stale: newer message from orders@supplier.example.org: \"€1,000\"; nothing sent"
    );
    assert_eq!(stub.requests().len(), cases.len() + 1);
}

#[test]
fn only_an_akoe_that_could_not_answer_exits_non_zero() {
    let stub = StubDaemon::start().unwrap();
    let cases = [
        (RpcError::not_found(NotFoundOf::Account, "mail-me"), 1),
        (RpcError::not_found(NotFoundOf::Source, "mail-me"), 1),
        (RpcError::internal("the store cannot be read"), 70),
    ];
    for (e, code) in cases {
        stub.error::<ReplyRequest>(e);
        let run = reply(&stub, "mail-me");
        assert_eq!(run.code, code, "{run:?}");
        assert!(run.stderr.starts_with("mail-me: "), "{run:?}");
    }
    let stopped = tempfile::tempdir().unwrap();
    let request = ephor::reply(&block("mail-me"), "", &descriptor(), "Thanks.");
    let run = forge("reply", &request, stopped.path());
    assert_eq!(run.code, 69);
    assert!(
        run.stderr.contains("akoed connection refused at"),
        "{run:?}"
    );
}

#[test]
fn a_request_with_no_target_or_text_fails_and_reaches_no_akoed() {
    let stub = StubDaemon::start().unwrap();
    let no_text = ephor::messages(&block("mail-me"), "");
    let run = forge("reply", &no_text, stub.path());
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        "mail-me: failed: the request carries no target\n"
    );
    assert!(stub.received().is_empty());
}
