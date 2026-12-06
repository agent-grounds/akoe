//! The rest of `akoe:attention` against the pinned ephor
//! (§FS-interfaces.8): a merge of two issued ids alone asks nothing and makes
//! no row (§FS-names.1.4); a gap asks for the owner until it is acknowledged,
//! and its receipt alone keeps a row that asks for no one
//! (§FS-record.3.4, §FS-interfaces.8.1). Since ephor makes the matter key the
//! row's id, no other `custom-status` source under `me` may use the key
//! `akoe:attention`; here a second one runs beside it under a key of its own.

use serde_json::{Value, json};

use crate::loop_contract;
use crate::loop_pin;
use crate::loop_script as fake;
use crate::loop_world::{SUPPLIER, World, said};

const ATTENTION: &str = "akoe:attention";
const BACKUPS: &str = "backups:copy";

#[test]
fn a_merge_of_two_issued_ids_alone_makes_no_attention_row() {
    let Some(ephor) = loop_pin::ephor("loop_attention merge") else {
        return;
    };
    let mut w = World::new(ephor);
    let (a, b) = ("<c1@supplier.example.org>", "<c2@supplier.example.org>");
    w.deliver(a, "Crates", "Ten crates?", None, "2026-12-01T08:00:00Z");
    w.deliver(b, "Crates", "Or twelve?", None, "2026-12-01T08:05:00Z");
    w.refreshed();
    assert!(w.row("mail-me:k1").is_some() && w.row("mail-me:k2").is_some());
    // The supplier's reply shows the two to be one thread.
    let both = akoe_testkit::Mail::new()
        .id("<c3@supplier.example.org>")
        .from(SUPPLIER)
        .to("owner@example.org")
        .subject("Re: Crates")
        .in_reply_to(b)
        .references(&format!("{a} {b}"))
        .text("Twelve, then.")
        .build();
    w.peers.imap.deliver("INBOX", both, "2026-12-01T10:00:00Z");
    w.content("Twelve, then.");
    w.refreshed();
    for row in ["mail-me:k1", "mail-me:k2"] {
        let r = w.listed(row);
        let messages = r["raw"]["threads"][0]["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3, "{row} shows the whole thread: {r}");
    }
    let thread = w.akoe_json(&["thread", "--account", "mail-me", "k1"]);
    assert!(
        thread.to_string().contains("k2"),
        "the merge shows in akoe thread: {thread}"
    );
    assert!(
        w.row(ATTENTION).is_none(),
        "a merge asks nothing: {:?}",
        w.feed()
    );
    let last = loop_contract::envelopes(&w.forge_log()).pop().unwrap();
    assert_eq!(last["matters"], json!([]), "{last}");
}

#[test]
fn an_acknowledged_gaps_receipt_alone_keeps_a_row_that_asks_for_no_one() {
    let Some(ephor) = loop_pin::ephor("loop_attention gap") else {
        return;
    };
    let w = World::new(ephor);
    // A second custom-status source under `me`, keyed apart.
    let script = w.dir().join("bin").join("backup-status");
    let envelope = json!({"v": 1, "matters": [{"key": BACKUPS, "kind": "status",
        "title": "Backups: copied", "state": "ok", "time": "2026-12-01T06:00:00Z"}]});
    std::fs::write(
        &script,
        format!("#!/bin/sh\ncat > \"$EPHOR_ANSWER\" <<'E'\n{envelope}\nE\n"),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut status = w.status();
    let providers = status["projects"]["me"]["providers"]
        .as_array_mut()
        .unwrap();
    providers.push(json!({"provider": "custom-status", "command": script, "format": "answer"}));
    w.configure(status);
    w.refreshed();
    assert!(w.row(BACKUPS).is_some() && w.row(ATTENTION).is_none());

    // A gap the session cannot recover fails the source and asks.
    let gap = json!({"kind": "gap", "from": "2026-12-01T08:00:00Z", "to": "2026-12-01T11:00:00Z"});
    fake::send(&w.wa, fake::step(gap));
    w.refresh_until("the gap", |w| w.row(ATTENTION).is_some());
    let out = w.refresh();
    assert!(
        !out.status.success(),
        "the source fails whole: {}",
        said(&out)
    );
    let line =
        "wa-me: messages between 2026-12-01T08:00Z and 2026-12-01T11:00Z cannot be recovered";
    assert!(said(&out).contains(line), "{}", said(&out));
    let row = w.listed(ATTENTION);
    assert_eq!(row["needs_response"], true, "{row}");
    assert_eq!(
        item(&row)["resolve"],
        "sudo -u akoe akoe ack-gap wa-me 1",
        "{row}"
    );

    // Acknowledged with a receipt, and the session renews its lease.
    let (code, said_) = w.akoe(&["ack-gap", "wa-me", "1", "--receipt", "7"]);
    assert_eq!(code, 0, "{said_}");
    fake::lease(&w.wa);
    w.refresh_until("the source vouching again", |w| {
        w.refresh().status.success()
    });
    let row = w.listed(ATTENTION);
    assert_eq!(
        row["needs_response"], false,
        "a receipt asks for no one: {row}"
    );
    assert_eq!(item(&row)["item"], "receipt", "{row}");
    let title = row["title"].as_str().unwrap();
    assert!(
        title.starts_with("Akoe: nothing needs you: wa-me messages "),
        "{title}"
    );
    assert!(title.ends_with(" acknowledged as lost"), "{title}");

    // Only Akoe's source answers under the key `akoe:attention`.
    let me: Vec<Value> = w
        .feed()
        .into_iter()
        .filter(|r| r["project"] == "me" && r["source"] == "custom-status")
        .collect();
    let keys: Vec<&Value> = me.iter().map(|r| &r["id"]).collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_eq!(
        keys.iter().filter(|k| **k == ATTENTION).count(),
        1,
        "{keys:?}"
    );
    assert_eq!(w.listed(BACKUPS)["needs_response"], false);
}

/// The row's one item.
fn item(row: &Value) -> &Value {
    let items = row["raw"]["items"].as_array().expect("the row lists items");
    assert_eq!(items.len(), 1, "{row}");
    &items[0]
}
