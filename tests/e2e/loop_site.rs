//! The turns of §FS-loop.5 that come from the site rather than the send,
//! against the pinned ephor: Akoe's service down while ephor holds a saved
//! send (§FS-loop.2.1), a provider the owner renamed, which re-keys every row
//! (§FS-interfaces.1.2) into no project's feed (§FS-loop.5.1), and an account
//! restored from a copy, which answers a replay from the restored ledger and
//! holds anything new for a person (§FS-record.2.3).

use serde_json::{Value, json};

use crate::loop_contract::{self, reply_calls};
use crate::loop_pin;
use crate::loop_script::{self as fake, ANA, BO};
use crate::loop_world::{Options, World, said};

const ROW: &str = "mail-me:k1";

#[test]
fn a_send_held_while_the_service_is_down_goes_out_once_it_is_back() {
    let Some(ephor) = loop_pin::ephor("loop_site down") else {
        return;
    };
    let mut w = World::new(ephor);
    let o12 = "<o12@supplier.example.org>";
    w.deliver(
        o12,
        "Order 12",
        "Can you confirm?",
        None,
        "2026-12-01T09:00:00Z",
    );
    w.refreshed();
    w.draft(ROW, "Confirmed.");
    w.d.stop().unwrap();

    // ephor shows the source unreachable and keeps the saved send.
    let out = w.reply(ROW, None);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        w.thread(ROW).get("pending_reply").is_some(),
        "{}",
        said(&out)
    );
    let out = w.refresh();
    assert!(!out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("unreachable"), "{}", said(&out));
    assert!(w.row(ROW).is_some(), "the last rows stay");
    assert_eq!(w.submissions(), 0, "Akoe admitted nothing");

    // Back, `p` sends it once.
    w.d.start().unwrap();
    let out = w.reply(ROW, None);
    assert!(out.status.success(), "{}", said(&out));
    let answer = reply_calls(&w.forge_log()).pop().unwrap().answer;
    assert_eq!(answer, Some(json!({"status": "accepted"})));
    assert_eq!(w.submissions(), 1);
}

#[test]
fn a_renamed_provider_keys_every_row_anew_until_the_name_is_put_back() {
    let Some(ephor) = loop_pin::ephor("loop_site rename") else {
        return;
    };
    let mut w = World::new(ephor);
    let old = ANA.row();
    let new = old.replacen("wa-me-direct", "chat-me", 1);
    fake::from(&w.wa, ANA, "a1", "2026-12-01T08:00:00Z", "Friday?");
    w.content("Friday?");
    w.refresh_until("Ana's message", |w| w.row(&old).is_some());
    let draft = w.draft(&old, "Yes, Friday.");
    assert!(
        draft.starts_with(w.dir().join("private")),
        "{}",
        draft.display()
    );
    let before = w.listed(&old);
    assert_eq!(before["project"], "me", "the fallback claim: {before}");

    let pasted = w.status();
    let mut renamed = pasted.clone();
    let mut blocks = renamed["sources"].as_array_mut().unwrap().iter_mut();
    let block = blocks.find(|b| b["provider"] == "wa-me-direct").unwrap();
    block["provider"] = json!("chat-me");
    w.configure(renamed);
    w.refreshed();
    assert!(w.row(&old).is_none(), "{:?}", w.feed());
    // §FS-loop.5.1: no claim names `chat-me`, so its row is in no project's feed.
    let row = unattributed(&w, &new);
    assert!(w.row(&new).is_none(), "{:?}", w.feed());
    let me = w.json(&["feed", "--project", "me"]);
    let me = me.as_array().expect("the feed is a list");
    assert!(me.iter().all(|r| r["id"] != new), "{me:?}");
    assert!(w.thread(&new).get("draft").is_none_or(Value::is_null));
    assert_eq!(
        row["raw"]["threads"], before["raw"]["threads"],
        "the same answer"
    );
    // Akoe answered as before: it never reads the provider.
    let messages: Vec<Value> = loop_contract::calls(&w.forge_log())
        .into_iter()
        .filter(|c| c.cmd == "messages" && c.request["config"]["account"] == "wa-me")
        .filter_map(|c| c.answer)
        .collect();
    let (first, last) = (&messages[0], messages.last().unwrap());
    assert_eq!(first, last);

    // Put back as printed, the row, its claim and its draft are there again.
    w.configure(pasted);
    w.refreshed();
    assert!(w.row(&new).is_none());
    assert_eq!(w.listed(&old)["project"], "me");
    assert_eq!(w.thread(&old)["draft"]["text"], "Yes, Friday.");
}

#[test]
fn a_restored_account_answers_a_replay_and_holds_anything_new() {
    let Some(ephor) = loop_pin::ephor("loop_site restore") else {
        return;
    };
    let options = Options {
        chat_timeout: Some(1),
        ..Options::default()
    };
    let mut w = World::with(ephor, options);
    fake::from(&w.wa, ANA, "a1", "2026-12-01T08:00:00Z", "Friday?");
    fake::from(&w.wa, BO, "b1", "2026-12-01T08:10:00Z", "Lunch?");
    w.content("Friday?");
    w.content("Lunch?");
    w.refresh_until("both chats", |w| {
        w.row(&ANA.row()).is_some() && w.row(&BO.row()).is_some()
    });
    // Operation 1 is accepted after ephor's timeout ended the call.
    fake::send(&w.wa, json!({"do": "hang"}));
    let out = w.reply(&ANA.row(), Some("Yes, Friday works"));
    assert!(said(&out).contains("timed out"), "{}", said(&out));
    fake::send(&w.wa, json!({"do": "release", "outcome": "accepted"}));
    w.eventually("the outcome", || {
        w.akoe(&["operation", "--account", "wa-me", "1"]).1["outcome"] == "accepted"
    });
    let copies = w.dir().join("copies");
    assert_eq!(w.akoe(&["backup", copies.to_str().unwrap()]).0, 0);
    // Only `wa-me` is put back.
    std::fs::remove_dir_all(copies.join("mail-me")).unwrap();
    assert_eq!(w.akoe(&["restore", copies.to_str().unwrap()]).0, 0);

    // The replay is answered from the restored ledger.
    let out = w.reply(&ANA.row(), Some("Yes, Friday works"));
    assert!(out.status.success(), "{}", said(&out));
    let answer = reply_calls(&w.forge_log()).pop().unwrap().answer;
    assert_eq!(answer, Some(json!({"status": "accepted"})));

    // Anything new is `unknown`, naming the copy, and ephor holds it.
    let out = w.reply(&BO.row(), Some("See you at 1"));
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let answer = reply_calls(&w.forge_log()).pop().unwrap().answer.unwrap();
    assert_eq!(answer["status"], "unknown", "{answer}");
    let note = answer["note"].as_str().unwrap();
    assert!(
        note.starts_with("wa-me: restored from a copy of "),
        "{note}"
    );
    let release = "check what was sent since and run akoe release-restore wa-me";
    assert!(note.ends_with(release), "{note}");
    assert!(w.thread(&BO.row()).get("pending_reply").is_some());
    w.refreshed();
    let row = w.listed("akoe:attention");
    assert_eq!(row["needs_response"], true, "{row}");
    assert!(row.to_string().contains("release-restore wa-me"), "{row}");
    assert_eq!(w.wa.submissions().unwrap(), 1, "nothing new went out");

    // The person resolves the held send in ephor, then releases the account.
    w.ok(&["reply", &BO.row(), "--resolve", "not-sent"]);
    w.refreshed();
    assert_eq!(
        w.listed("akoe:attention")["needs_response"],
        true,
        "still held"
    );
    assert_eq!(w.akoe(&["release-restore", "wa-me"]).0, 0);
    w.refreshed();
    assert!(w.row("akoe:attention").is_none(), "{:?}", w.feed());
    w.lease();
    let out = w.reply(&BO.row(), Some("See you at 1"));
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(w.wa.submissions().unwrap(), 2);
}

/// `row` among what nothing claimed (ephor's `feed --unattributed`).
fn unattributed(w: &World, row: &str) -> Value {
    let rows = w.json(&["feed", "--unattributed"]);
    let rows = rows.as_array().expect("the feed is a list");
    let found = rows.iter().find(|r| r["id"] == row);
    found
        .unwrap_or_else(|| panic!("{row} is not unattributed: {rows:?}"))
        .clone()
}
