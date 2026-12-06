//! The `akoe:attention` row, as ephor's custom-status source reads it: it
//! lists every unknown operation and every unacknowledged gap, each asking for
//! the person with the command that clears it, never a merge, and is omitted
//! when nothing is listed (§FS-interfaces.8, §FS-interfaces.8.1).

use serde_json::{Value, json};

use super::fixture::{ANA, ANA_CHAT, ana_chat, chat, unit};
use super::keeper::{Keeper, account};

/// `wa-me` and a mail account, `mail-me`, both on the fake network.
const MAIN: &str = r#"accounts = ["wa-me", "mail-me"]

[identities]
whatsapp = ["+15550100"]
mail = ["owner@example.org"]
"#;

const MAIL_ME: &str = r#"network = "mail"

[mail]
address = "owner@example.org"
imap = { host = "imap.example.org" }
smtp = { host = "smtp.example.org" }

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
selection = "all-delivered"
"#;

/// Ana's message, and a reply to it through `akoe-forge` that the network
/// leaves `unknown`: operation 1, on the ephor row of `~1`.
fn unknown_reply(k: &Keeper) {
    k.lease();
    k.deliver(
        &ana_chat(),
        chat("a1", ANA, "Ana", "2026-12-01T08:00:00Z", "Two sacks?"),
    );
    k.sync();
    let answer = k.until(|a| a.len() == 1);
    let target = answer[0]["threads"][0]["reply"].clone();
    k.send(json!({"do": "unknown", "why": "no acknowledgement came"}));
    let (code, unknown) = k.reply(&target, "Yes, two.");
    assert_eq!(
        (code, unknown["status"].as_str()),
        (0, Some("unknown")),
        "{unknown}"
    );
}

fn items(envelope: &Value) -> Vec<Value> {
    envelope["matters"][0]["data"]["items"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn nothing_listed_is_no_row() {
    // §FS-interfaces.8: with nothing listed the answer carries no matter.
    let k = Keeper::start(&account("all", ""));
    k.lease();
    k.sync();
    assert_eq!(k.attention(), json!({"v": 1, "matters": []}));
}

#[test]
fn an_unknown_operation_and_a_gap_each_ask_until_cleared() {
    // §FS-interfaces.8, §FS-interfaces.8.1: the count, the first item's words, each command.
    let k = Keeper::start(&account("all", ""));
    unknown_reply(&k);
    let row = format!("wa-me:{}", unit(ANA_CHAT, 1));
    let one = k.attention();
    assert_eq!(one["needs_response"], true);
    assert_eq!(
        one["matters"][0]["title"],
        "Akoe: 1 needs you: wa-me operation 1 may have reached the network"
    );
    let op = &items(&one)[0];
    assert_eq!(op["item"], "operation");
    assert_eq!(
        op["resolve"],
        "sudo -u akoe akoe resolve wa-me 1 sent|not-sent"
    );
    assert_eq!(op["row"], row.as_str());
    assert_eq!(op["asks"], true);
    assert_eq!(k.attention(), one, "nothing joined or left: the same time");
    k.step(json!({"kind": "gap", "from": "2026-12-01T08:00:00Z", "to": "2026-12-01T11:00:00Z"}));
    k.sync();
    let two = k.attention();
    assert_eq!(
        two["matters"][0]["title"],
        "Akoe: 2 need you: wa-me operation 1 may have reached the network"
    );
    let kinds: Vec<Value> = items(&two).iter().map(|i| i["item"].clone()).collect();
    assert_eq!(kinds, [json!("operation"), json!("gap")]);
    assert!(
        two["matters"][0]["time"] != one["matters"][0]["time"],
        "an item joined"
    );
    // No content: neither Ana's words nor the reply's.
    let text = two.to_string();
    assert!(
        !text.contains("Two sacks") && !text.contains("Yes, two"),
        "{text}"
    );
    let (code, _, err) = k.akoe(&["resolve", "wa-me", "1", "sent"]);
    assert_eq!(code, 0, "{err}");
    let gap = items(&k.attention());
    assert_eq!(gap.len(), 1);
    assert_eq!(gap[0]["resolve"], "sudo -u akoe akoe ack-gap wa-me 1");
    let (code, _, err) = k.akoe(&["ack-gap", "wa-me", "1"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(k.attention(), json!({"v": 1, "matters": []}));
    // A later trouble brings the same key back.
    k.step(json!({"kind": "gap", "from": "2026-12-02T08:00:00Z", "to": "2026-12-02T09:00:00Z"}));
    k.sync();
    let again = k.attention();
    assert_eq!(again["matters"][0]["key"], "akoe:attention");
    assert_eq!(
        items(&again)[0]["resolve"],
        "sudo -u akoe akoe ack-gap wa-me 2"
    );
}

/// A mail from Cy with `id`, and the threads it names.
fn mailbox(aliases: &[&str], id: &str, at: &str) -> Value {
    json!({"do": "mailbox", "conversation": {
        "venue": {"kind": "mail-thread", "aliases": aliases},
        "messages": [{
            "native_id": id, "author": "cy@example.com", "sent_at": at, "received_at": at,
            "words": "Hello", "attachments": {"kind": "known", "files": []},
            "addressing": {"mentions": []},
            "recipients": {"to": ["owner@example.org"], "cc": [], "bcc": []},
        }],
    }})
}

#[test]
fn a_merge_neither_makes_nor_keeps_the_row_and_is_named_only_by_thread() {
    // §FS-interfaces.8, §FS-names.1.4: matters ruling V-D03, a merge asks nothing.
    let k = Keeper::start_with(
        MAIN,
        &[("wa-me", &account("all", "")), ("mail-me", MAIL_ME)],
    );
    let mail = k.d.fake("mail-me").unwrap();
    let send = |c: Value| {
        use std::io::Write;
        let path = mail.dir().join("commands.jsonl");
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(f, "{c}").unwrap();
    };
    send(mailbox(
        &["<c1@example.com>"],
        "<c1@example.com>",
        "2026-12-01T08:00:00Z",
    ));
    send(mailbox(
        &["<c2@example.com>"],
        "<c2@example.com>",
        "2026-12-01T08:05:00Z",
    ));
    let block = k.block("mail-me", "mail-me", "all");
    assert_eq!(k.forge_messages(&block).unwrap().len(), 2);
    unknown_reply(&k);
    let both = ["<c1@example.com>", "<c2@example.com>", "<c3@example.com>"];
    send(mailbox(&both, "<c3@example.com>", "2026-12-01T10:00:00Z"));
    let rows = k.forge_messages(&block).unwrap();
    assert_eq!(rows.len(), 2, "both rows stay");
    let (code, out, err) = k.akoe(&["thread", "--account", "mail-me", "k1"]);
    assert_eq!(code, 0, "{err}");
    let thread: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        thread["merged"][0]["id"], "k2",
        "the merge is in `akoe thread`"
    );
    let listed = k.attention();
    let items = items(&listed);
    assert_eq!(items.len(), 1, "the operation alone: {listed}");
    assert_eq!(items[0]["account"], "wa-me");
    let text = listed.to_string();
    assert!(!text.contains("mail-me") && !text.contains("k2"), "{text}");
    let (code, _, err) = k.akoe(&["resolve", "wa-me", "1", "not-sent"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        k.attention(),
        json!({"v": 1, "matters": []}),
        "the merge keeps no row"
    );
}
