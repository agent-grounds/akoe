//! `retire` and `purge` through `akoed`: a unit named by the account and its
//! id or by ephor's row key, resolved through the configured providers; purge
//! only of a retired unit with no `unknown` operation left without a finding
//! (§AR-rpc.2.2, §AR-store.5, §AR-store.2.1).

use akoe_model::Finding;
use akoe_rpc::request::{PurgeRequest, ResolveRequest, RetireRequest, UnitTarget};
use akoe_rpc::{ClientError, ErrorCode, NotFoundOf};
use serde_json::json;

use super::{daemon, json, leave_attempting, ran, seed_thread, store};

#[test]
fn retire_takes_a_row_key_or_an_account_and_names_the_unit() {
    // §AR-rpc.2.2: the provider resolves through akoed's own configuration.
    let mut d = daemon();
    let (_, k1) = seed_thread(&d);
    d.start().unwrap();
    let row = format!("mail-me:{k1}");
    let out = d.akoe(&["retire", &row], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    assert_eq!(
        json(&out),
        json!({"account": "mail-me", "unit": k1.as_str()})
    );
    // Retired already: done again, recording nothing more.
    let out = d.akoe(&["retire", "mail-me", k1.as_str()], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    // An unknown provider and an unknown unit are each not found.
    let client = d.client();
    let row = |row: &str| RetireRequest {
        target: UnitTarget::Row { row: row.into() },
    };
    for (request, of) in [
        (row("mail-nobody:k1"), NotFoundOf::Source),
        (row("mail-me:k99"), NotFoundOf::Conversation),
    ] {
        match client.call(request) {
            Err(ClientError::Rpc(e)) => {
                assert_eq!((e.code, e.of), (ErrorCode::NotFound, Some(of)), "{e:?}");
            }
            other => panic!("{other:?}"),
        }
    }
    let (code, _, err) = ran(&d.akoe(&["retire", "mail-nobody:k1"], None).unwrap());
    assert_eq!(code, 5, "{err}");
    d.stop().unwrap();
    let units = store(&d, "mail-me").read().unwrap().units().unwrap();
    let retirement = units[0].retirement.expect("retired");
    assert!(units[0].retired);
    assert_eq!(retirement.generation.0, 0);
    // §AR-overview.6: the log names the account and a key, never the unit's id.
    assert!(
        d.log().contains("retired account=mail-me conv="),
        "{}",
        d.log()
    );
    assert!(!d.log().contains("example.com"), "{}", d.log());
}

#[test]
fn purge_waits_for_the_retirement_and_for_every_unknown_to_be_resolved() {
    // §AR-store.5: purge refuses unless the unit is retired and its
    // conversation has no unknown operation without a finding.
    let mut d = daemon();
    let (key, k1) = seed_thread(&d);
    let n = leave_attempting(&d, key);
    d.start().unwrap();
    let client = d.client();
    let purge = || PurgeRequest {
        target: UnitTarget::Unit {
            account: "mail-me".parse().unwrap(),
            unit: k1.clone(),
        },
    };
    let refused = |r: Result<_, ClientError>| match r {
        Err(ClientError::Rpc(e)) if e.code == ErrorCode::Refused => e,
        other => panic!("not refused: {other:?}"),
    };
    let e = refused(client.call(purge()));
    assert_eq!(e.message, "purge: the unit is not retired; nothing deleted");
    let out = d.akoe(&["retire", "mail-me", k1.as_str()], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    let e = refused(client.call(purge()));
    assert_eq!(e.operation, Some(n), "the refusal names the operation");
    let (code, _, err) = ran(&d.akoe(&["purge", "mail-me", k1.as_str()], None).unwrap());
    assert_eq!(code, 2, "{err}");
    client
        .call(ResolveRequest {
            account: "mail-me".parse().unwrap(),
            operation: n,
            finding: Finding::NotSent,
        })
        .unwrap();
    let out = d.akoe(&["purge", "mail-me", k1.as_str()], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    assert_eq!(
        json(&out),
        json!({"account": "mail-me", "unit": k1.as_str()})
    );
    d.stop().unwrap();
    let mut store = store(&d, "mail-me");
    let tx = store.read().unwrap();
    assert!(tx.units().unwrap()[0].purged_at.is_some());
    let op = tx.operation(n).unwrap().unwrap();
    // Recovery and the finding rewrote the row; it still records its unit.
    assert!(op.payload.is_none() && op.frozen.is_none() && op.purged_at.is_some());
    assert!(d.log().contains("purged account=mail-me"), "{}", d.log());
}
