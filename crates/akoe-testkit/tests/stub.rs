//! The stub daemon frames and grants as `akoed` does, so a client tested
//! against it meets the protocol it will meet (§AR-rpc.1, §AR-overview.2).

use akoe_model::Outcome;
use akoe_rpc::answer_admin::{PairAnswer, PairProgress, PairReply};
use akoe_rpc::answer_send::ReplyAnswer;
use akoe_rpc::request::{PairRequest, ReplyRequest, StatusRequest};
use akoe_rpc::{Client, ClientError, ErrorCode, Method, Request, Socket};
use akoe_testkit::stub::{PairScript, StubDaemon};

fn reply() -> ReplyRequest {
    ReplyRequest {
        account: "mail-me".parse().unwrap(),
        target: serde_json::json!({"akoe": 1}),
        text: "Thanks.".into(),
    }
}

#[test]
fn answers_in_order_and_records_each_request_with_its_socket() {
    let stub = StubDaemon::start().unwrap();
    let client = Client::new(stub.socket_dir());
    let accepted = ReplyAnswer {
        outcome: Outcome::Accepted,
        operation: None,
        note: None,
    };
    stub.ok::<ReplyRequest>(accepted.clone());
    assert_eq!(client.call(reply()).unwrap(), accepted);
    let received = stub.received();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].socket, Socket::Send);
    assert!(
        received[0]
            .line
            .starts_with("{\"v\":1,\"method\":\"reply\"")
    );
    assert_eq!(stub.requests(), [Request::Reply(reply())]);
}

#[test]
fn the_wrong_socket_is_refused_without_spending_the_scripted_answer() {
    let stub = StubDaemon::start().unwrap();
    let client = Client::new(stub.socket_dir());
    stub.ok::<StatusRequest>(akoe_rpc::answer_read::StatusAnswer { accounts: vec![] });
    let Err(ClientError::Rpc(e)) = client.call_on(Socket::Admin, StatusRequest {}) else {
        panic!("the admin socket does not answer status")
    };
    assert_eq!(e.code, ErrorCode::WrongSocket);
    assert!(client.call(StatusRequest {}).is_ok());
}

#[test]
fn nothing_scripted_is_a_loud_internal_error() {
    let stub = StubDaemon::start().unwrap();
    let client = Client::new(stub.socket_dir());
    let Err(ClientError::Rpc(e)) = client.call(StatusRequest {}) else {
        panic!("an unscripted method is not answered ok")
    };
    assert_eq!(e.code, ErrorCode::Internal);
    assert!(e.message.contains("no answer scripted for status"));
    stub.silent(Method::Status);
    // A connection closed before the answer broke (§FS-interfaces.1.1.1).
    assert!(matches!(
        client.call(StatusRequest {}),
        Err(ClientError::Io(_))
    ));
}

#[test]
fn pair_plays_its_script_and_records_the_replies() {
    let stub = StubDaemon::start().unwrap();
    let client = Client::new(stub.socket_dir());
    let scope = akoe_model::Scope {
        name: "all".parse().unwrap(),
        version: akoe_model::scope::ScopeVersion(1),
        start_date: None,
        owner: vec!["owner@example.org".parse().unwrap()],
        network: akoe_model::scope::NetworkScope::Chat(akoe_model::scope::ChatScope {
            selection: akoe_model::scope::ChatSelection::Direct,
            rooms: vec![],
            excluded: vec![],
            edit_window_days: None,
        }),
    };
    stub.pair(PairScript {
        steps: vec![
            PairProgress::Code {
                code: "ABCD-1234".into(),
            },
            PairProgress::Prompt {
                question: "Name?".into(),
                secret: false,
            },
        ],
        end: Ok(PairAnswer {
            account: "wa-me".parse().unwrap(),
            identity: "+15550100".parse().unwrap(),
            scope,
        }),
    });
    let mut shown = Vec::new();
    let answer = client
        .pair(
            PairRequest {
                account: "wa-me".parse().unwrap(),
            },
            |p| {
                shown.push(p.clone());
                matches!(p, PairProgress::Prompt { .. })
                    .then(|| PairReply::Text { text: "Bo".into() })
            },
        )
        .unwrap();
    assert_eq!(answer.identity.as_str(), "+15550100");
    assert_eq!(shown.len(), 2);
    assert_eq!(stub.pair_replies(), [PairReply::Text { text: "Bo".into() }]);
}

#[test]
fn a_denied_socket_refuses_this_user_until_allowed() {
    let stub = StubDaemon::start().unwrap();
    let client = Client::new(stub.socket_dir());
    stub.deny(Socket::Read).unwrap();
    match client.call(StatusRequest {}) {
        Err(ClientError::Denied { .. }) => {}
        // Root connects whatever the mode; nothing to check then.
        Err(ClientError::Rpc(_)) => return,
        other => panic!("{other:?}"),
    }
    stub.allow(Socket::Read).unwrap();
    assert!(matches!(
        client.call(StatusRequest {}),
        Err(ClientError::Rpc(_))
    ));
}
