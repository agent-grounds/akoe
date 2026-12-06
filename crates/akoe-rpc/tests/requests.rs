//! Every request survives the wire unchanged, and the examples of §AR-rpc are
//! framed as the spec writes them (§AR-rpc.1, §AR-rpc.2).

mod common;

use akoe_model::OperationNumber;
use akoe_rpc::request::*;
use akoe_rpc::views::*;
use akoe_rpc::{Method, decode_request, encode_request};
use common::*;

fn every_request() -> Vec<Request> {
    let acct = || p("mail-me");
    vec![
        MessagesRequest {
            account: acct(),
            scope: p("all"),
        }
        .into(),
        ThreadRequest {
            account: p("wa-me"),
            conversation: p("15550142@s.whatsapp.net~4"),
        }
        .into(),
        OperationRequest {
            account: acct(),
            which: OperationRef::Number(OperationNumber(41)),
        }
        .into(),
        OperationRequest {
            account: acct(),
            which: OperationRef::Key(p("lead-12-outreach-1")),
        }
        .into(),
        WaitRequest {
            account: acct(),
            after: Cursor("c:1841".into()),
        }
        .into(),
        StatusRequest {}.into(),
        AttentionRequest {}.into(),
        ConfigShowRequest {}.into(),
        ConfigSourcesRequest {}.into(),
        ReplyRequest {
            account: acct(),
            target: descriptor(),
            text: "Thanks, confirmed.".into(),
        }
        .into(),
        SendRequest {
            account: p("mail-sourcing"),
            as_project: p("crop-warden"),
            key: p("lead-12-outreach-1"),
            to: vec!["orders@supplier.example.org".into()],
            cc: vec![],
            subject: Some("Seed potatoes".into()),
            label: Some("suppliers".into()),
            body: "Hello Bo,\n".into(),
            reply_to: None,
        }
        .into(),
        SettleRequest {
            account: acct(),
            scope: p("all"),
            conversation: p("k1"),
        }
        .into(),
        PairRequest { account: acct() }.into(),
        RetireRequest {
            target: UnitTarget::Unit {
                account: acct(),
                unit: p("k1"),
            },
        }
        .into(),
        PurgeRequest {
            target: UnitTarget::Row {
                row: "wa-me-direct:15550142@s.whatsapp.net~3".into(),
            },
        }
        .into(),
        ResolveRequest {
            account: acct(),
            operation: OperationNumber(10),
            finding: p("not-sent"),
        }
        .into(),
        AckGapRequest {
            account: p("wa-me"),
            gap: p("2"),
            receipt_days: Some(7),
        }
        .into(),
        ResetIdentityRequest { account: acct() }.into(),
        BackupRequest {
            directory: "/var/backups/akoe".into(),
        }
        .into(),
        RestoreRequest {
            directory: "/var/backups/akoe".into(),
        }
        .into(),
        ReleaseRestoreRequest { account: acct() }.into(),
        ReloadRequest {}.into(),
    ]
}

#[test]
fn every_request_round_trips_and_every_method_is_covered() {
    let mut seen = std::collections::HashSet::new();
    for r in every_request() {
        let line = encode_request(&r);
        assert!(line.starts_with("{\"v\":1,\"method\":\""), "{line}");
        let method = r.method();
        assert!(
            line.contains(&format!("\"method\":\"{}\"", method.name())),
            "{line}"
        );
        assert_eq!(decode_request(&line).unwrap(), r, "{line}");
        seen.insert(method);
    }
    for m in Method::ALL {
        assert!(seen.contains(&m), "no request for {m}");
    }
}

#[test]
fn a_row_key_is_passed_on_unparsed() {
    // §AR-rpc.2.2: the client holds nothing, so the key travels as it stands.
    let r: Request = RetireRequest {
        target: UnitTarget::Row {
            row: "wa-me-direct:15550142@s.whatsapp.net~3".into(),
        },
    }
    .into();
    assert_eq!(
        encode_request(&r),
        "{\"v\":1,\"method\":\"retire\",\"row\":\"wa-me-direct:15550142@s.whatsapp.net~3\"}\n"
    );
}

#[test]
fn a_send_request_freezes_its_descriptor() {
    let mut s = SendRequest {
        account: p("mail-sourcing"),
        as_project: p("crop-warden"),
        key: p("lead-12-reply-1"),
        to: vec![],
        cc: vec![],
        subject: None,
        label: None,
        body: "Friday works.\n".into(),
        reply_to: Some(descriptor()),
    };
    assert_eq!(
        s.payload().unwrap().reply_to.unwrap().conversation.get(),
        17
    );
    s.reply_to = Some(serde_json::json!({"akoe": 2}));
    assert!(s.payload().is_err());
}
