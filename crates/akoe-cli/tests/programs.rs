//! The four commands for programs print JSON on stdout and exit by the
//! answer, so a program that reads only the exit code never takes `unknown`
//! for success (§AR-rpc.3, §FS-interfaces.4).

mod common;

use akoe_model::diagnosis::{CannotVouch, Refusal};
use akoe_model::payload::PayloadPart;
use akoe_model::{CalendarDate, Finding, OperationKind, OperationNumber, OperationState, Outcome};
use akoe_rpc::answer_read::{
    FindingView, OperationAnswer, OperationView, RestoreHold, ThreadAnswer, WaitAnswer,
};
use akoe_rpc::answer_send::SendAnswer;
use akoe_rpc::request::{OperationRef, OperationRequest, SendRequest, ThreadRequest, WaitRequest};
use akoe_rpc::views::Cursor;
use akoe_rpc::{NotFoundOf, Request, RpcError, Socket};
use akoe_testkit::stub::StubDaemon;
use common::{akoe, p};
use serde_json::json;

fn sent(outcome: Outcome, note: Option<&str>) -> SendAnswer {
    SendAnswer {
        operation: Some(OperationNumber(41)),
        key: p("lead-12-outreach-1"),
        outcome,
        accepted_at: (outcome == Outcome::Accepted).then(|| p("2026-10-13T14:02:11Z")),
        attempted_now: true,
        conversation: Some(p("k9")),
        note: note.map(Into::into),
    }
}

#[test]
fn send_prints_the_outcome_and_the_conversation_and_exits_by_it() {
    // §FS-interfaces.4.1's example.
    let stub = StubDaemon::start().unwrap();
    let body = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(body.path(), "Do you have seed potatoes?\n").unwrap();
    let body_path = body.path().to_str().unwrap();
    let args = [
        "send",
        "--account",
        "mail-sourcing",
        "--as",
        "crop-warden",
        "--key",
        "lead-12-outreach-1",
        "--to",
        "orders@supplier.example.org",
        "--subject",
        "Seed potatoes",
        "--label",
        "suppliers",
        "--body-file",
        body_path,
    ];
    stub.ok::<SendRequest>(sent(Outcome::Accepted, None));
    let run = akoe(&args, stub.path());
    assert_eq!(run.code, 0, "{run:?}");
    assert_eq!(
        run.json(),
        json!({"operation": 41, "key": "lead-12-outreach-1", "outcome": "accepted",
            "accepted_at": "2026-10-13T14:02:11Z", "attempted_now": true, "conversation": "k9"})
    );
    let received = stub.received();
    assert_eq!(received[0].socket, Socket::Send);
    let Some(Request::Send(request)) = &received[0].request else {
        panic!("{received:?}")
    };
    assert_eq!(request.as_project.as_str(), "crop-warden");
    assert_eq!(request.to, ["orders@supplier.example.org"]);
    assert_eq!(request.subject.as_deref(), Some("Seed potatoes"));
    assert_eq!(request.label.as_deref(), Some("suppliers"));
    assert_eq!(request.body, "Do you have seed potatoes?\n");
    assert_eq!(request.reply_to, None);

    stub.ok::<SendRequest>(sent(
        Outcome::Unknown,
        Some("operation 41 may have reached the network; resolve it with akoe resolve"),
    ));
    let run = akoe(&args, stub.path());
    assert_eq!(run.code, 6, "unknown exits 6, on stdout: {run:?}");
    assert_eq!(run.json()["outcome"], "unknown");

    stub.ok::<SendRequest>(sent(Outcome::Rejected, Some("550 no such user")));
    assert_eq!(akoe(&args, stub.path()).code, 3);
}

#[test]
fn a_refused_send_exits_2_with_its_diagnosis_on_stderr() {
    // §AR-rpc.3's example: the key is already in the ledger with other words.
    let stub = StubDaemon::start().unwrap();
    let body = tempfile::NamedTempFile::new().unwrap();
    let conflict = Refusal::KeyConflict {
        key: p("lead-12-outreach-1"),
        operation: OperationNumber(41),
        differs: PayloadPart::Body,
    };
    stub.error::<SendRequest>(RpcError::refusal(&conflict));
    let run = akoe(
        &[
            "send",
            "--account",
            "mail-sourcing",
            "--as",
            "crop-warden",
            "--key",
            "lead-12-outreach-1",
            "--to",
            "orders@supplier.example.org",
            "--body-file",
            body.path().to_str().unwrap(),
        ],
        stub.path(),
    );
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "mail-sourcing: refused: key lead-12-outreach-1 is operation 41 with a different body\n"
    );
}

#[test]
fn a_reply_passes_the_descriptor_as_it_stands() {
    let stub = StubDaemon::start().unwrap();
    let body = tempfile::NamedTempFile::new().unwrap();
    let descriptor = r#"{"akoe":1,"account":"0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60","conversation":17,"generation":3}"#;
    stub.ok::<SendRequest>(sent(Outcome::Accepted, None));
    let base = [
        "send",
        "--account",
        "mail-sourcing",
        "--as",
        "crop-warden",
        "--key",
        "k-2",
    ];
    let file = body.path().to_str().unwrap();
    let run = akoe(
        &[&base[..], &["--reply-to", descriptor, "--body-file", file]].concat(),
        stub.path(),
    );
    assert_eq!(run.code, 0, "{run:?}");
    let Some(Request::Send(request)) = &stub.received()[0].request else {
        panic!()
    };
    assert_eq!(
        request.reply_to,
        Some(serde_json::from_str(descriptor).unwrap())
    );
    assert!(request.to.is_empty());

    // One destination only, and a descriptor must be JSON: usage, never refused.
    let both = [
        &base[..],
        &[
            "--to",
            "bo@example.org",
            "--reply-to",
            descriptor,
            "--body-file",
            file,
        ],
    ]
    .concat();
    for args in [
        both,
        [&base[..], &["--reply-to", "k9", "--body-file", file]].concat(),
        [&base[..], &["--body-file", file]].concat(),
        [
            &base[..],
            &["--to", "bo@example.org", "--body-file", "/nonexistent/F"],
        ]
        .concat(),
    ] {
        let run = akoe(&args, stub.path());
        assert_eq!(run.code, 64, "{run:?}");
    }
    assert_eq!(stub.received().len(), 1);
}

#[test]
fn thread_prints_the_conversation_or_exits_4_or_5() {
    let stub = StubDaemon::start().unwrap();
    stub.ok::<ThreadRequest>(ThreadAnswer {
        conversation: p("k9"),
        units: vec![],
        merged: vec![],
    });
    let run = akoe(&["thread", "--account", "mail-sourcing", "k9"], stub.path());
    assert_eq!(
        (run.code, run.json()),
        (0, json!({"conversation": "k9", "units": []}))
    );
    assert_eq!(stub.received()[0].socket, Socket::Read);

    stub.error::<ThreadRequest>(RpcError::cannot_vouch(&CannotVouch::ReadIncomplete(
        "read of INBOX".into(),
    )));
    let run = akoe(&["thread", "--account", "mail-sourcing", "k9"], stub.path());
    assert_eq!(
        (run.code, run.stderr.as_str()),
        (4, "mail-sourcing: read of INBOX did not finish\n")
    );

    stub.error::<ThreadRequest>(RpcError::not_found(NotFoundOf::Conversation, "k99"));
    let run = akoe(
        &["thread", "--account", "mail-sourcing", "k99"],
        stub.path(),
    );
    assert_eq!(
        (run.code, run.stderr.as_str()),
        (5, "mail-sourcing: no such conversation: k99\n")
    );
}

fn recorded(state: OperationState, finding: Option<Finding>) -> OperationAnswer {
    OperationAnswer::Recorded(Box::new(OperationView {
        number: OperationNumber(41),
        kind: OperationKind::Send,
        state,
        outcome: state.outcome(),
        key: Some(p("lead-12-outreach-1")),
        as_project: Some(p("crop-warden")),
        conversation: p("k9"),
        finding: finding.map(|finding| FindingView {
            finding,
            at: p("2026-10-14T08:00:00Z"),
            by_uid: 1000,
        }),
        evidence: vec![],
        admitted_at: p("2026-10-13T14:02:10Z"),
        attempted_at: None,
        outcome_at: None,
        native_id: None,
        network_id: None,
        note: None,
    }))
}

#[test]
fn operation_exits_by_the_recorded_outcome_and_finding() {
    // §FS-interfaces.4.3: 0 accepted or found sent, 3 rejected or not sent, 6 unknown.
    let stub = StubDaemon::start().unwrap();
    let cases = [
        (recorded(OperationState::Accepted, None), 0),
        (recorded(OperationState::Unknown, Some(Finding::Sent)), 0),
        (recorded(OperationState::Rejected, None), 3),
        (recorded(OperationState::Unknown, Some(Finding::NotSent)), 3),
        (recorded(OperationState::Unknown, None), 6),
        (
            OperationAnswer::Held(RestoreHold {
                operation: None,
                outcome: Outcome::Unknown,
                note: "restored from a copy of 2026-12-01".into(),
                copy: p::<CalendarDate>("2026-12-01"),
            }),
            6,
        ),
    ];
    for (answer, code) in cases {
        stub.ok::<OperationRequest>(answer.clone());
        let run = akoe(
            &[
                "operation",
                "--account",
                "mail-sourcing",
                "--key",
                "lead-12-outreach-1",
            ],
            stub.path(),
        );
        assert_eq!(run.code, code, "{run:?}");
        assert_eq!(
            serde_json::from_value::<OperationAnswer>(run.json()).unwrap(),
            answer
        );
    }
    stub.ok::<OperationRequest>(recorded(OperationState::Accepted, None));
    assert_eq!(
        akoe(
            &["operation", "--account", "mail-sourcing", "41"],
            stub.path()
        )
        .code,
        0
    );
    let whiches: Vec<OperationRef> = stub
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Operation(o) => Some(o.which),
            _ => None,
        })
        .collect();
    assert_eq!(
        whiches.last(),
        Some(&OperationRef::Number(OperationNumber(41)))
    );
    assert_eq!(whiches[0], OperationRef::Key(p("lead-12-outreach-1")));
    // Neither, or both, is a usage error.
    assert_eq!(
        akoe(&["operation", "--account", "mail-sourcing"], stub.path()).code,
        64
    );
    assert_eq!(
        akoe(
            &["operation", "--account", "m", "--key", "k", "41"],
            stub.path()
        )
        .code,
        64
    );
}

#[test]
fn wait_exits_75_on_a_quiet_day_and_0_when_someone_wrote() {
    // §FS-interfaces.4.4's example.
    let stub = StubDaemon::start().unwrap();
    let quiet = WaitAnswer {
        cursor: Cursor("c:1841".into()),
        conversations: vec![],
        inbound: false,
        incomparable: false,
    };
    stub.ok::<WaitRequest>(quiet);
    let run = akoe(
        &["wait", "--account", "mail-sourcing", "--after", "c:1841"],
        stub.path(),
    );
    assert_eq!(run.code, 75);
    assert_eq!(run.json()["cursor"], "c:1841");

    let moved = WaitAnswer {
        cursor: Cursor("c:1847".into()),
        conversations: vec![p("k9")],
        inbound: true,
        incomparable: false,
    };
    stub.ok::<WaitRequest>(moved);
    let run = akoe(
        &["wait", "--account", "mail-sourcing", "--after", "c:1841"],
        stub.path(),
    );
    assert_eq!(run.code, 0);
    assert_eq!(run.json()["conversations"], json!(["k9"]));
    let Some(Request::Wait(w)) = &stub.received()[1].request else {
        panic!()
    };
    assert_eq!(w.after, Cursor("c:1841".into()));

    stub.error::<WaitRequest>(RpcError::cannot_vouch(&CannotVouch::ReadIncomplete(
        "read of Sent".into(),
    )));
    let run = akoe(
        &["wait", "--account", "mail-sourcing", "--after", "c:1847"],
        stub.path(),
    );
    assert_eq!(
        run.code, 4,
        "a read that does not complete is never 75: {run:?}"
    );
}
