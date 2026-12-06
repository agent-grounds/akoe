//! One request per connection over a real Unix socket, the socket granting
//! the method (§AR-rpc.1, §AR-overview.2).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::thread;

use akoe_model::diagnosis::Refusal;
use akoe_rpc::frame::{Answer, decode_request, encode_answer};
use akoe_rpc::request::{ReplyRequest, StatusRequest};
use akoe_rpc::views::Done;
use akoe_rpc::{Client, ClientError, ErrorCode, Request, RpcError, Socket, SocketDir};

/// Answers `connections` requests on `send.sock` as `akoed` would: the wrong
/// socket first, then a refusal for a reply.
fn serve(listener: UnixListener, connections: usize) -> thread::JoinHandle<Vec<Request>> {
    thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..connections {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let request = decode_request(&line).unwrap();
            let answer: Answer<Done> = if request.method().socket() != Socket::Send {
                Answer::Error(RpcError::wrong_socket(request.method(), Socket::Send))
            } else {
                Answer::Error(RpcError::refusal(&Refusal::CannotSend))
            };
            (&stream)
                .write_all(encode_answer(&answer).as_bytes())
                .unwrap();
            seen.push(request);
        }
        seen
    })
}

#[test]
fn the_socket_not_the_method_name_grants() {
    let dir = tempfile::tempdir().unwrap();
    let sockets = SocketDir::new(dir.path());
    let server = serve(UnixListener::bind(sockets.path(Socket::Send)).unwrap(), 2);
    let client = Client::new(sockets);

    let wrong = client.call_on(Socket::Send, StatusRequest {}).unwrap_err();
    let ClientError::Rpc(e) = &wrong else {
        panic!("{wrong}")
    };
    assert_eq!(e.code, ErrorCode::WrongSocket);
    assert_eq!(
        e.message,
        "status is not answered on send.sock; it belongs on read.sock"
    );
    assert_eq!(wrong.exit_code(), 77);

    let reply = ReplyRequest {
        account: "slack-ag".parse().unwrap(),
        target: serde_json::json!({"akoe": 1}),
        text: "Thanks.".into(),
    };
    let refused = client.call(reply).unwrap_err();
    let ClientError::Rpc(e) = &refused else {
        panic!("{refused}")
    };
    assert_eq!(e.code, ErrorCode::Refused);
    assert_eq!(e.message, "this account cannot send");
    assert_eq!(refused.exit_code(), 2);

    let seen = server.join().unwrap();
    assert_eq!(seen.len(), 2);
}
