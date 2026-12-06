//! `akoe send` as crop-warden runs it: a new mail under its caller key, its
//! replay answered from the ledger, an `unknown` rerun that sends nothing, a
//! definite failure tried again into the same conversation, a reply through
//! `--reply-to`, and the label room a mail found sent puts its thread in
//! (§FS-interfaces.4.1, §FS-sending.7, §FS-sending.10.1, §FS-names.3.3).
//! The account is `mail-sourcing`, as the examples name it.

use serde_json::{Value, json};

use crate::sending::{OWNER, SUPPLIER, World, log_is_clean, named_account, owners, supplier};

const ACCOUNT: &str = "mail-sourcing";
const KEY: &str = "lead-12-outreach-1";

fn world() -> World {
    let head = "senders = [\"crop-warden\"]\n";
    World::named(ACCOUNT, &named_account(ACCOUNT, head), &[])
}

/// `akoe send` of the lead-12 mail with `body`, `extra` arguments added.
fn send(w: &World, key: &str, body: &[u8], extra: &[&str]) -> (i32, Value, String) {
    let file = w.body_file(&format!("{key}.txt"), body);
    let mut args = vec![
        "send",
        "--account",
        ACCOUNT,
        "--as",
        "crop-warden",
        "--key",
        key,
    ];
    args.extend([
        "--to",
        SUPPLIER,
        "--subject",
        "Seed potatoes",
        "--label",
        "suppliers",
    ]);
    args.extend(["--body-file", &file]);
    args.extend_from_slice(extra);
    w.akoe(&args)
}

#[test]
fn a_send_prints_its_operation_and_its_replay_the_recorded_acceptance() {
    // §FS-interfaces.4.1's example, and §FS-sending.10.1's rerun of an accepted key.
    let w = world();
    let body = b"Do you have seed potatoes?";
    let (code, first, _) = send(&w, KEY, body, &[]);
    assert_eq!(code, 0, "{first}");
    let keys: Vec<&String> = first.as_object().unwrap().keys().collect();
    let printed = [
        "accepted_at",
        "attempted_now",
        "conversation",
        "key",
        "operation",
        "outcome",
    ];
    assert_eq!(keys, printed, "{first}");
    assert_eq!(first["operation"], 1);
    assert_eq!(
        (&first["key"], &first["outcome"]),
        (&json!(KEY), &json!("accepted"))
    );
    assert_eq!(
        (&first["attempted_now"], &first["conversation"]),
        (&json!(true), &json!("k1"))
    );
    let (code, again, _) = send(&w, KEY, body, &[]);
    assert_eq!(code, 0, "{again}");
    assert_eq!(again["attempted_now"], false);
    assert_eq!(
        (&again["operation"], &again["accepted_at"]),
        (&json!(1), &first["accepted_at"])
    );
    let at = first["accepted_at"].as_str().unwrap();
    let line = format!("accepted earlier at {at}; nothing sent now");
    assert_eq!(again["note"], json!(line), "{again}");
    assert_eq!(w.submissions(), 1);
    log_is_clean(&w, &["seed potatoes", KEY]);
}

#[test]
fn the_conversation_is_reported_once_seen_and_a_reply_to_it_answers_within_it() {
    // §FS-interfaces.4.1: `k1` is issued at admission; §FS-interfaces.4.2 then threads the reply.
    let w = world();
    let (_, first, _) = send(&w, KEY, b"Do you have seed potatoes?", &[]);
    assert_eq!(first["conversation"], "k1");
    assert!(w.refresh().is_empty(), "no message of it observed yet");
    let (_, op) = w.operation(&["1"]);
    let own = op["native_id"].as_str().unwrap().to_owned();
    let at = op["outcome_at"].as_str().unwrap().to_owned();
    let mut copy = owners(&own, &at, "Do you have seed potatoes?");
    copy["recipients"] = json!({"to": [SUPPLIER], "cc": [], "bcc": []});
    let answer = "<r1@supplier.example.org>";
    let mut reply = supplier(answer, "2026-12-06T09:00:00Z", "Yes, Agria and Nicola.");
    reply["recipients"] = json!({"to": [OWNER], "cc": [], "bcc": []});
    w.deliver(&[&own, answer], vec![copy, reply]);
    let rows = w.refresh();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["id"], "k1");
    let (code, thread, _) = w.akoe(&["thread", "--account", ACCOUNT, "k1"]);
    assert_eq!(code, 0, "{thread}");
    let text = thread.to_string();
    assert!(
        text.contains("crop-warden") && text.contains("Yes, Agria"),
        "{thread}"
    );
    let target = rows[0]["threads"][0]["reply"].to_string();
    let file = w.body_file("follow.txt", b"Ten sacks of Agria, please.");
    let (code, out, err) = w.akoe(&[
        "send",
        "--account",
        ACCOUNT,
        "--as",
        "crop-warden",
        "--key",
        "lead-12-reply-1",
        "--body-file",
        &file,
        "--reply-to",
        &target,
    ]);
    assert_eq!(
        (code, &out["conversation"]),
        (0, &json!("k1")),
        "{out} {err}"
    );
    // The recipients and subject are the conversation's, never the arguments'.
    let (code, _, err) = w.akoe(&[
        "send",
        "--account",
        ACCOUNT,
        "--as",
        "crop-warden",
        "--key",
        "lead-12-reply-2",
        "--body-file",
        &file,
        "--reply-to",
        &target,
        "--to",
        "bo@example.com",
    ]);
    assert_eq!(code, 64, "a usage error, nothing admitted: {err}");
    assert_eq!(w.submissions(), 2);
}

#[test]
fn an_unknown_send_rerun_with_its_key_answers_unknown_and_sends_nothing() {
    // §FS-sending.7's example, and §FS-interfaces.4.3's after a restart.
    let mut w = world();
    w.script(json!({"do": "fault", "point": "silence"}));
    let body = b"Do you have seed potatoes?";
    let (code, out, _) = send(&w, KEY, body, &[]);
    assert_eq!((code, &out["outcome"]), (6, &json!("unknown")), "{out}");
    assert_eq!(out["conversation"], "k1", "named whatever the outcome");
    w.d.restart().unwrap();
    let (code, again, _) = send(&w, KEY, body, &[]);
    assert_eq!((code, &again["outcome"]), (6, &json!("unknown")), "{again}");
    assert_eq!(again["attempted_now"], false);
    let (code, op) = w.operation(&["--key", KEY]);
    assert_eq!((code, &op["outcome"]), (6, &json!("unknown")), "{op}");
    assert_eq!(w.submissions(), 1);
}

#[test]
fn a_definite_failure_tried_again_under_its_key_keeps_its_conversation() {
    // §FS-sending.7: the newest operation under the key, in the same conversation.
    let w = world();
    w.script(json!({"do": "reject", "why": "554 relay refused"}));
    let body = b"Do you have seed potatoes?";
    let (code, first, _) = send(&w, KEY, body, &[]);
    assert_eq!(
        (code, &first["outcome"]),
        (3, &json!("rejected")),
        "{first}"
    );
    let (code, retried, _) = send(&w, KEY, body, &[]);
    assert_eq!((code, &retried["operation"]), (0, &json!(2)), "{retried}");
    assert_eq!(retried["conversation"], first["conversation"]);
    let (code, op) = w.operation(&["--key", KEY]);
    assert_eq!((code, &op["number"]), (0, &json!(2)), "{op}");
    assert_eq!(w.submissions(), 2);
}

#[test]
fn a_send_found_sent_is_accepted_with_no_acceptance_time() {
    // §FS-interfaces.4.1.1: `"accepted_at": null` and a note, exit 0.
    let w = world();
    w.script(json!({"do": "unknown", "why": "no reply after the final dot"}));
    let body = b"Do you have seed potatoes?";
    assert_eq!(send(&w, KEY, body, &[]).0, 6);
    assert_eq!(w.resolve(1, "sent"), 0);
    let (code, out, _) = send(&w, KEY, body, &[]);
    assert_eq!((code, &out["outcome"]), (0, &json!("accepted")), "{out}");
    assert_eq!(out["accepted_at"], Value::Null);
    let note = "a person found operation 1 sent; the network never acknowledged it";
    assert_eq!(out["note"], note, "{out}");
    assert_eq!(w.submissions(), 1);
}

#[test]
fn a_send_found_sent_puts_its_thread_in_its_label_room() {
    // §FS-names.3.3: lead 12's first mail, with --label suppliers, ends unknown; the room
    // waits for the person's finding, and the supplier's reply carries no label.
    let w = world();
    w.script(json!({"do": "unknown", "why": "no reply after the final dot"}));
    assert_eq!(send(&w, KEY, b"Do you have seed potatoes?", &[]).0, 6);
    let own = w.submitted_id(1);
    let quote = "<q1@supplier.example.org>";
    let words = "€4 a sack.";
    let reply = supplier(quote, "2026-10-13T15:00:00Z", words);
    w.deliver(&[own.as_str(), quote], vec![reply]);
    let rows = w.refresh();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].get("room").is_none(), "{:#}", rows[0]);
    assert_eq!(w.resolve(1, "sent"), 0);
    let rows = w.refresh();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let room = format!("mail:{OWNER}/label/suppliers");
    assert_eq!(rows[0]["room"], json!(room), "{:#}", rows[0]);
    assert!(rows[0].to_string().contains(words), "{:#}", rows[0]);
}

#[test]
fn a_body_that_is_not_utf8_or_a_project_not_listed_admits_nothing() {
    // §FS-interfaces.4.1.1 (exit 64) and §FS-sending.8's example (`--as rhei`, exit 2).
    let w = world();
    assert_eq!(send(&w, KEY, &[0xff, 0xfe, 0x41], &[]).0, 64);
    let file = w.body_file("rhei.txt", b"Hello");
    let (code, _, err) = w.akoe(&[
        "send",
        "--account",
        ACCOUNT,
        "--as",
        "rhei",
        "--key",
        "rhei-1",
        "--to",
        SUPPLIER,
        "--body-file",
        &file,
    ]);
    assert_eq!(code, 2);
    assert_eq!(
        err.trim_end(),
        "mail-sourcing: refused: rhei is not among this account's senders"
    );
    assert_eq!(w.operation(&["1"]).0, 5, "nothing was admitted");
    assert_eq!(w.submissions(), 0);
}
