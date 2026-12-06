//! A gap the keeper cannot recover fails the source, naming the account and
//! the interval, and asks for a person in `akoe:attention` until it is
//! acknowledged; the acknowledgement is kept for good, vouches for nothing
//! now, and may leave a receipt that never asks (§FS-record.3.4,
//! §FS-record.3.4.1, §FS-interfaces.8).
//!
//! A state proof: the fake reports the gap the test injects, so these show
//! what an acknowledgement does to the declared coverage and the record, not
//! that a keeper detects a gap, which only a live session shows.

use std::time::Duration;

use akoe_model::Timestamp;
use serde_json::{Value, json};

use super::keeper::{Keeper, account};

const INTERVAL: &str = "between 2026-12-01T08:00Z and 2026-12-01T11:00Z";

fn gap(k: &Keeper) {
    gap_over(k, "2026-12-01T08:00:00Z", "2026-12-01T11:00:00Z");
}

fn gap_over(k: &Keeper, from: &str, to: &str) {
    k.lease();
    k.sync();
    k.until(|a| a.is_empty());
    k.step(json!({"kind": "gap", "from": from, "to": to}));
    k.sync();
}

fn parse(v: &Value) -> Timestamp {
    v.as_str().unwrap().parse().unwrap()
}

fn matter(envelope: &Value) -> &Value {
    let matters = envelope["matters"].as_array().unwrap();
    assert_eq!(matters.len(), 1, "akoe:attention alone: {envelope}");
    assert_eq!(matters[0]["key"], "akoe:attention");
    assert_eq!(matters[0]["state"], "attention");
    &matters[0]
}

#[test]
fn a_gap_fails_the_source_and_asks_until_acknowledged_then_a_receipt_asks_nothing() {
    // §FS-record.3.4's example: a week's receipt; messages answers once WhatsApp is observed again.
    let k = Keeper::start(&account("all", ""));
    gap(&k);
    let f = k.until_fails(|f| f.line.contains("cannot be recovered"));
    assert_eq!(
        f.line,
        format!("wa-me: messages {INTERVAL} cannot be recovered")
    );
    assert_eq!(f.code, 1);
    let asking = k.attention();
    assert_eq!(asking["needs_response"], true);
    let m = matter(&asking);
    assert_eq!(
        m["title"],
        format!("Akoe: 1 needs you: wa-me messages {INTERVAL} cannot be recovered")
    );
    let item = &m["data"]["items"][0];
    assert_eq!(item["item"], "gap");
    assert_eq!(item["resolve"], "sudo -u akoe akoe ack-gap wa-me 1");
    assert_eq!(item["asks"], true);
    let (code, _, err) = k.akoe(&["ack-gap", "wa-me", "1", "--receipt", "7"]);
    assert_eq!(code, 0, "{err}");
    let receipt = k.attention();
    assert_eq!(receipt["needs_response"], false, "a receipt never asks");
    let m = matter(&receipt);
    assert_eq!(
        m["title"],
        format!("Akoe: nothing needs you: wa-me messages {INTERVAL} acknowledged as lost")
    );
    let item = &m["data"]["items"][0];
    assert_eq!(
        (item["item"].as_str(), &item["asks"]),
        (Some("receipt"), &json!(false))
    );
    let week = Duration::from_secs(7 * 24 * 60 * 60);
    assert_eq!(
        parse(&item["since"]).plus(week),
        parse(&item["until"]),
        "a week"
    );
    // Acknowledged, the gap vouches for nothing now; the keeper observes WhatsApp again.
    let f = k.messages().unwrap_err();
    assert!(f.line.starts_with("wa-me: cannot vouch: "), "{f:?}");
    k.step(json!({"kind": "answer"}));
    k.sync();
    k.until(|a| a.is_empty());
    let (code, shown, err) = k.akoe(&["config", "show"]);
    assert_eq!(code, 0, "{err}");
    let shown: Value = serde_json::from_str(&shown).unwrap();
    let kept = &shown["accounts"][0]["acknowledged_gaps"][0]["interval"];
    assert_eq!(
        kept,
        &json!({"from": "2026-12-01T08:00:00Z", "to": "2026-12-01T11:00:00Z"}),
        "listed for good"
    );
}

#[test]
fn an_acknowledged_gap_vouches_for_nothing_while_the_keeper_is_cut_off() {
    // §FS-record.3.4's example: still cut off, `messages` keeps failing as unable to vouch.
    let k = Keeper::start(&account("all", ""));
    gap(&k);
    k.step(json!({"kind": "disconnect", "why": "the linked device is offline"}));
    k.until_fails(|f| f.line.contains("cannot be recovered"));
    let (code, _, err) = k.akoe(&["ack-gap", "wa-me", "1"]);
    assert_eq!(code, 0, "{err}");
    let f = k.until_fails(|f| !f.line.contains("cannot be recovered"));
    assert!(f.line.starts_with("wa-me: cannot vouch: "), "{f:?}");
    // Acknowledged with no receipt, nothing is listed: no row.
    assert_eq!(k.attention(), json!({"v": 1, "matters": []}));
}

#[test]
fn an_interval_end_with_seconds_is_written_in_full() {
    // §FS-record.3.4.1: to the minute when the seconds are zero, otherwise in full RFC 3339.
    let k = Keeper::start(&account("all", ""));
    gap_over(&k, "2026-12-01T08:00:07Z", "2026-12-01T11:00:00Z");
    let interval = "between 2026-12-01T08:00:07Z and 2026-12-01T11:00Z";
    let f = k.until_fails(|f| f.line.contains("cannot be recovered"));
    assert_eq!(
        f.line,
        format!("wa-me: messages {interval} cannot be recovered")
    );
    let m = matter(&k.attention()).clone();
    assert_eq!(
        m["title"],
        format!("Akoe: 1 needs you: wa-me messages {interval} cannot be recovered")
    );
}
