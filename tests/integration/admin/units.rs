//! `retire` and `purge` through `akoed`: a unit named by the account and its
//! id or by ephor's row key, resolved through the configured providers; purge
//! only of a retired unit with no `unknown` operation left without a finding,
//! and a purge that clears the full quota attention asked it for
//! (§AR-rpc.2.2, §AR-store.5, §AR-store.5.1, §AR-store.2.1).

use akoe_model::payload::Payload;
use akoe_model::{Finding, Generation, OperationKind, Outcome};
use akoe_rpc::answer_read::AttentionWhat;
use akoe_rpc::request::{
    AttentionRequest, PurgeRequest, ResolveRequest, RetireRequest, StatusRequest, UnitTarget,
};
use akoe_rpc::{ClientError, ErrorCode, NotFoundOf};
use akoe_store::NewOperation;
use serde_json::json;

use super::{MAIL_ME, MAIN, at, daemon, json, leave_attempting, ran, seed_thread, store};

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

#[test]
fn purge_clears_the_full_quota_attention_lists() {
    // §AR-store.5.1: attention names purge as a full quota's command, beside raising
    // the quota, and the pages a purge frees no longer count, so the quota clears.
    let text = "Ten crates of seed potatoes, please. ".repeat(16 * 1024);
    purge_clears_a_quota_filled_by(1, &text);
}

#[test]
fn purge_clears_a_quota_ordinary_replies_filled() {
    // §AR-store.5.1: a reply of ordinary size frees bytes inside pages still in use, so the
    // purge compacts the file, and the quota its replies filled clears.
    purge_clears_a_quota_filled_by(200, "Ten crates of seed potatoes, please, by Friday.");
}

/// Seeds `count` accepted replies of `text` in a retired thread, declares the
/// record's size the quota, and purges the thread through `akoed`.
fn purge_clears_a_quota_filled_by(count: u64, text: &str) {
    let mut d = daemon();
    let (key, k1) = seed_thread(&d);
    let full = {
        let mut store = store(&d, "mail-me");
        let tx = store.begin().unwrap();
        let unit = tx.newest_unit(key).unwrap();
        for g in 0..count {
            let n = tx
                .admit(&NewOperation {
                    kind: OperationKind::Reply,
                    conversation: key,
                    generation: Some(Generation(g)),
                    caller_key: None,
                    unit,
                    payload: Payload::Reply {
                        text: text.to_owned(),
                    },
                    uid: 1000,
                    project: None,
                    at: at("2026-12-01T09:00:00Z"),
                })
                .unwrap();
            tx.freeze(n, text.as_bytes(), None).unwrap();
            tx.mark_attempting(n, at("2026-12-01T09:00:01Z")).unwrap();
            tx.set_generation(key, Generation(g + 1)).unwrap();
            let accepted = at("2026-12-01T09:00:02Z");
            tx.record_outcome(
                n,
                Outcome::Accepted,
                None,
                None,
                accepted,
                Some(Generation(g + 1)),
            )
            .unwrap();
        }
        tx.retire_unit(unit.unwrap(), 1000, at("2026-12-02T08:00:00Z"))
            .unwrap();
        tx.commit().unwrap();
        store.record_bytes().unwrap()
    };
    let quota = format!("network = \"mail\"\nquota = {full}\n");
    let account = MAIL_ME.replacen("network = \"mail\"\n", &quota, 1);
    d.write_config(MAIN, &[("mail-me", &account)]).unwrap();
    d.start().unwrap();
    let client = d.client();
    let listed = client.call(AttentionRequest {}).unwrap();
    assert_eq!(listed.items.len(), 1, "{listed:?}");
    assert_eq!(
        listed.items[0].what,
        AttentionWhat::Quota {
            bytes: full,
            full: true
        }
    );
    assert_eq!(
        listed.items[0].resolve,
        "sudo -u akoe akoe purge mail-me <conversation>, \
         or raise quota in mail-me.toml and run sudo -u akoe akoe reload"
    );
    let out = d.akoe(&["purge", "mail-me", k1.as_str()], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    let status = client.call(StatusRequest {}).unwrap();
    let bytes = status.accounts[0].record_bytes;
    assert!(
        bytes < full,
        "{bytes} bytes after the purge of a {full}-byte quota"
    );
    let attention = client.call(AttentionRequest {}).unwrap();
    assert!(attention.items.is_empty(), "{attention:?}");
}
