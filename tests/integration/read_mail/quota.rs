//! The record quota on the read path: a read whose commit would take the
//! record past the quota records nothing and fails the source, naming the
//! quota, and once the quota is raised the next read records the mail
//! (§AR-store.5.1).

use akoe_rpc::request::{ReloadRequest, StatusRequest};
use akoe_rpc::{ClientError, ErrorCode};
use akoe_testkit::Akoed;

use super::{MAIN, crates_thread, daemon, forge_request, mail_me, messages};
use crate::script::{mail, mailbox, send};

/// The record's size, as `status` states it.
fn record_bytes(d: &Akoed) -> u64 {
    d.client().call(StatusRequest {}).unwrap().accounts[0].record_bytes
}

/// Writes `mail-me` with `quota`, or none, and reloads it.
fn requota(d: &Akoed, quota: Option<u64>) {
    let line = quota.map(|q| format!("quota = {q}\n")).unwrap_or_default();
    let file = mail_me(true).replacen("\n\n[mail]", &format!("\n{line}\n[mail]"), 1);
    d.write_config(MAIN, &[("mail-me", &file)]).unwrap();
    d.client().call(ReloadRequest {}).unwrap();
}

#[test]
fn a_read_that_would_pass_the_quota_records_nothing_and_the_source_fails() {
    // §AR-store.5.1: a commit that would take the record past the quota is rolled
    // back and names it; the read below the quota passes `vouch`'s check first.
    let mut d = daemon(true);
    let fake = d.fake("mail-me").unwrap();
    send(&fake, crates_thread());
    d.start().unwrap();
    assert_eq!(d.client().call(messages()).unwrap().units.len(), 1);
    let before = record_bytes(&d);
    let quota = before + 1;
    requota(&d, Some(quota));
    for n in 0..100 {
        let id = format!("<c{n}@example.com>");
        let words = format!("Crate order {n}, as discussed last week at the market.");
        let at = "2026-12-02T08:00:00Z";
        send(
            &fake,
            mailbox(&[&id], vec![mail(&id, "cy@example.com", at, &words)]),
        );
    }
    let full = format!("record quota {quota} bytes reached");
    match d.client().call(messages()) {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::CannotVouch);
            assert_eq!(e.message, full);
        }
        other => panic!("answered: {other:?}"),
    }
    let out = d.forge(&["messages"], &forge_request()).unwrap();
    assert!(!out.status.success(), "the source fails");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err.trim_end(), format!("mail-me: cannot vouch: {full}"));
    assert_eq!(record_bytes(&d), before, "nothing was recorded");
    // Raised, the next read records the mail, and the refused reads issued no id.
    requota(&d, None);
    let answer = d.client().call(messages()).unwrap();
    let mut ids: Vec<String> = answer.units.iter().map(|u| u.id.to_string()).collect();
    ids.sort();
    let mut issued: Vec<String> = (1..=101).map(|n| format!("k{n}")).collect();
    issued.sort();
    assert_eq!(ids, issued);
    assert!(record_bytes(&d) > before);
}
