//! `akoe-forge settle` prints `{}` once the network took the move, and says no
//! with a non-zero exit and one line, unlike a reply's typed refused
//! (§AR-forge.6, §FS-interfaces.3.3).

mod common;

use akoe_model::diagnosis::SettleRefusal;
use akoe_rpc::request::SettleRequest;
use akoe_rpc::views::Done;
use akoe_rpc::{Request, RpcError, Socket};
use akoe_testkit::ephor;
use akoe_testkit::stub::StubDaemon;
use common::forge;
use serde_json::json;

#[test]
fn a_settled_thread_prints_the_empty_object() {
    // §AR-forge.6's example: `s` on mail-me:k1 sends "target": "k1".
    let stub = StubDaemon::start().unwrap();
    stub.ok::<SettleRequest>(Done {});
    let block = ephor::source_block("mail-me", "/usr/bin/akoe-forge", "mail-me", "all", 60);
    let run = forge("settle", &ephor::settle(&block, "", "k1"), stub.path());
    assert_eq!((run.code, run.json()), (0, json!({})));
    let received = stub.received();
    assert_eq!(received[0].socket, Socket::Send);
    assert_eq!(
        received[0].request,
        Some(Request::Settle(SettleRequest {
            account: "mail-me".parse().unwrap(),
            scope: "all".parse().unwrap(),
            conversation: "k1".parse().unwrap(),
        }))
    );
}

#[test]
fn a_refusal_exits_1_naming_the_account_and_settle() {
    let stub = StubDaemon::start().unwrap();
    let wa = ephor::source_block("wa-me-direct", "akoe-forge", "wa-me", "direct", 60);
    stub.error::<SettleRequest>(RpcError::settle_refused(&SettleRefusal::Stream));
    let run = forge(
        "settle",
        &ephor::settle(&wa, "", "15550142@s.whatsapp.net~4"),
        stub.path(),
    );
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        "wa-me: refused: settle: a chat is never archived\n"
    );

    // §FS-interfaces.1.3's example: mail-small reads no archive folder.
    let small = ephor::source_block("mail-small", "akoe-forge", "mail-small", "all", 60);
    stub.error::<SettleRequest>(RpcError::settle_refused(&SettleRefusal::NoArchiveFolder));
    let run = forge("settle", &ephor::settle(&small, "", "k2"), stub.path());
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        "mail-small: refused: settle: no archive folder in this account's scope\n"
    );
}

#[test]
fn a_move_that_did_not_finish_fails_and_asking_again_settles() {
    let stub = StubDaemon::start().unwrap();
    let block = ephor::source_block("mail-me", "akoe-forge", "mail-me", "all", 60);
    stub.error::<SettleRequest>(RpcError::settle_failed("the move's answer was lost"));
    stub.ok::<SettleRequest>(Done {});
    let run = forge("settle", &ephor::settle(&block, "", "k1"), stub.path());
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        "mail-me: settle failed: the move's answer was lost\n"
    );
    let again = forge("settle", &ephor::settle(&block, "", "k1"), stub.path());
    assert_eq!((again.code, again.json()), (0, json!({})));
}

#[test]
fn a_target_that_is_not_an_id_fails_before_akoed() {
    let stub = StubDaemon::start().unwrap();
    let block = ephor::source_block("mail-me", "akoe-forge", "mail-me", "all", 60);
    let mut request = ephor::settle(&block, "", "k1");
    request["target"] = json!({"akoe": 1});
    let run = forge("settle", &request, stub.path());
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        "mail-me: failed: the request's target is missing or not a string\n"
    );
    assert!(stub.received().is_empty());
}
