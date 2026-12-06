//! A keeper source answers only while it holds its lease, earned on the
//! receiving session by the network's own answer and a completed sync, and
//! lost past the account's maximum age, when the session ends, and across a
//! restart; without it `akoe-forge` fails as unable to vouch, which ephor
//! shows as stale rows (§FS-record.3.2, §FS-record.3.3, §FS-record.3.7).
//! `akoe thread` is not held to the lease: it answers from the record
//! (§FS-interfaces.4.2.1).

use std::time::{Duration, Instant};

use serde_json::json;

use super::fixture::{ANA, ANA_CHAT, ana_chat, chat};
use super::keeper::{Failed, Keeper, account};

/// The failure of a source that cannot vouch: exit 1, one line naming the
/// account, which ephor reads as unable to vouch (§FS-record.3.2).
fn cannot_vouch(f: &Failed, why: &str) {
    assert_eq!(f.code, 1, "{f:?}");
    assert_eq!(f.line, format!("wa-me: cannot vouch: {why}"));
}

#[test]
fn a_keeper_vouches_only_with_an_answer_and_a_sync_on_its_receiving_session() {
    // §FS-record.3.3, §FS-record.3.2: a probe elsewhere, or a sync alone, is no lease.
    let mut k = Keeper::start(&account("all", ""));
    cannot_vouch(&k.messages().unwrap_err(), "the session has not caught up");
    k.step(json!({"kind": "probe"}));
    k.step(json!({"kind": "catch-up"}));
    k.sync();
    cannot_vouch(&k.messages().unwrap_err(), "the session has not caught up");
    k.step(json!({"kind": "answer"}));
    k.sync();
    k.until(|a| a.is_empty());
    // A restart starts without a lease and earns it again.
    k.restart(|k| {
        let at = "2026-12-01T08:00:00Z";
        k.deliver(
            &ana_chat(),
            chat("a1", ANA, "Ana", at, "Are you free Sunday?"),
        );
    });
    let f = k.until_fails(|_| true);
    cannot_vouch(&f, "the session has not caught up");
    k.step(json!({"kind": "answer"}));
    k.step(json!({"kind": "catch-up"}));
    k.sync();
    let answer = k.until(|a| a.len() == 1);
    assert_eq!(answer[0]["title"], "Ana: Are you free Sunday?");
}

#[test]
fn a_lease_is_lost_once_its_newest_evidence_is_older_than_the_maximum_age() {
    // §FS-record.3.7's example, at a three-second maximum age.
    let k = Keeper::start(&account("all", "max_lease_age_seconds = 3\n"));
    let leased = Instant::now();
    k.lease();
    k.sync();
    k.until(|a| a.is_empty());
    std::thread::sleep(Duration::from_millis(500));
    assert!(k.messages().is_ok(), "still within the maximum age");
    let f = k.until_fails(|f| f.line.contains("no network evidence"));
    assert!(
        leased.elapsed() >= Duration::from_secs(3),
        "never before the maximum age"
    );
    let seconds: u64 = f
        .line
        .strip_prefix("wa-me: cannot vouch: no network evidence for ")
        .and_then(|s| s.strip_suffix('s'))
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("{f:?}"));
    assert!(seconds > 3, "rounded up past the maximum: {f:?}");
    assert_eq!(f.code, 1);
    let (_, status, _) = k.akoe(&["status"]);
    assert!(status.contains("no network evidence"), "{status}");
    // The network answers on the session again: the lease is renewed.
    k.step(json!({"kind": "answer"}));
    k.sync();
    k.until(|a| a.is_empty());
}

#[test]
fn a_cut_connection_fails_the_source_until_a_new_session_catches_up() {
    // §FS-record.3.2: a running process is never a lease; the ended session's is gone.
    let k = Keeper::start(&account("all", ""));
    k.lease();
    k.sync();
    k.until(|a| a.is_empty());
    k.step(json!({"kind": "disconnect", "why": "the network cut it"}));
    let f = k.until_fails(|_| true);
    assert!(
        f.line == "wa-me: cannot vouch: the session ended"
            || f.line == "wa-me: cannot vouch: the session has not caught up",
        "{f:?}"
    );
    k.lease();
    k.sync();
    k.until(|a| a.is_empty());
}

#[test]
fn thread_answers_a_keeper_s_record_once_the_lease_is_lost() {
    // §FS-interfaces.4.2.1: from the record, lease or no lease; 5 before the first observation.
    let k = Keeper::start(&account("all", ""));
    let (code, out, err) = k.akoe(&["thread", "--account", "wa-me", ANA_CHAT]);
    assert_eq!((code, out.as_str()), (5, ""), "not observed yet: {err}");
    k.lease();
    let at = "2026-12-01T08:00:00Z";
    k.deliver(
        &ana_chat(),
        chat("a1", ANA, "Ana", at, "Are you free Sunday?"),
    );
    k.sync();
    k.until(|a| a.len() == 1);
    k.step(json!({"kind": "disconnect", "why": "the network cut it"}));
    let f = k.until_fails(|_| true);
    assert!(f.line.starts_with("wa-me: cannot vouch: "), "{f:?}");
    for id in [format!("{ANA_CHAT}~1"), ANA_CHAT.to_owned()] {
        let t = k.thread(&id);
        let messages = t["units"][0]["messages"].as_array().unwrap();
        let texts: Vec<&str> = messages
            .iter()
            .map(|m| m["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts, ["Are you free Sunday?"], "{id}: {t}");
    }
    let f = k.messages().unwrap_err();
    assert!(f.line.starts_with("wa-me: cannot vouch: "), "still: {f:?}");
}
