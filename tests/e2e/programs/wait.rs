//! `akoe wait` against the built `akoed`: the examples of §FS-interfaces.4.4
//! and §FS-interfaces.4.4.1, the owner's own message, and a read that does
//! not finish.

use serde_json::{Value, json};

use super::{ACCOUNT, OWNER, Ran, SUPPLIER, Session, mail, mailbox};

fn wait(s: &Session, after: &str) -> Ran {
    s.akoe(&["wait", "--account", ACCOUNT, "--after", after])
}

/// The supplier's thread with its messages `words`, a day apart.
fn supplier(words: &[&str]) -> Value {
    let ids: Vec<String> = (1..=words.len())
        .map(|n| format!("<o{n}@supplier.example.org>"))
        .collect();
    let messages = words
        .iter()
        .zip(&ids)
        .enumerate()
        .map(|(n, (w, id))| {
            mail(
                id,
                SUPPLIER,
                OWNER,
                &format!("2026-12-0{}T09:00:00Z", n + 1),
                w,
            )
        })
        .collect();
    let aliases: Vec<&str> = ids.iter().map(String::as_str).collect();
    mailbox(&aliases, messages)
}

#[test]
fn a_quiet_day_exits_75_and_the_next_day_names_the_conversation_that_moved() {
    // §FS-interfaces.4.4's and §FS-interfaces.4.4.1's examples: crop-warden's poll.
    let s = Session::new();
    s.command(supplier(&["How many sacks?"]));
    let s = s.started();
    let first = wait(&s, "");
    assert_eq!(
        first.code, 0,
        "an empty cursor cannot be compared: {first:?}"
    );
    assert_eq!(first.out.lines().count(), 1, "one JSON line: {first:?}");
    let answer = first.json();
    let keys: Vec<&str> = answer
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    for key in ["cursor", "conversations", "inbound", "incomparable"] {
        assert!(keys.contains(&key), "{key} in {answer}");
    }
    assert_eq!(answer["incomparable"], json!(true));
    let cursor = answer["cursor"].as_str().unwrap().to_owned();
    assert!(cursor.starts_with("c:"), "{answer}");
    // A quiet day: nothing new, exit 75, and the program reads nothing.
    let quiet = wait(&s, &cursor);
    assert_eq!(quiet.code, 75, "{quiet:?}");
    let quiet = quiet.json();
    assert_eq!(quiet["inbound"], json!(false));
    assert_eq!(quiet["incomparable"], json!(false));
    assert_eq!(quiet["conversations"], json!([]));
    let cursor = quiet["cursor"].as_str().unwrap().to_owned();
    // The next day the supplier answers.
    s.command(supplier(&["How many sacks?", "Two sacks ready on Friday."]));
    let moved = wait(&s, &cursor);
    assert_eq!(moved.code, 0, "{moved:?}");
    let moved = moved.json();
    assert_eq!(moved["conversations"], json!(["k1"]));
    assert_eq!(moved["inbound"], json!(true));
    assert_ne!(moved["cursor"], json!(cursor), "the cursor moved on");
    let after = wait(&s, moved["cursor"].as_str().unwrap());
    assert_eq!(after.code, 75, "nothing after the new cursor: {after:?}");
}

#[test]
fn only_the_owner_s_own_message_after_the_cursor_is_nothing_new() {
    // §FS-interfaces.4.4: 0 only when someone other than the owner wrote.
    let s = Session::new();
    s.command(supplier(&["How many sacks?"]));
    let s = s.started();
    let cursor = wait(&s, "").json()["cursor"].as_str().unwrap().to_owned();
    let mut thread = supplier(&["How many sacks?"]);
    let mut own = mail(
        "<a2@example.org>",
        OWNER,
        SUPPLIER,
        "2026-12-02T10:00:00Z",
        "Two.",
    );
    own["recipients"]["to"] = json!([SUPPLIER]);
    let messages = thread["conversation"]["messages"].as_array_mut().unwrap();
    messages.push(own);
    thread["conversation"]["venue"]["aliases"] =
        json!(["<o1@supplier.example.org>", "<a2@example.org>"]);
    s.command(thread);
    let ran = wait(&s, &cursor);
    assert_eq!(ran.code, 75, "the owner's own words are not news: {ran:?}");
    assert_eq!(ran.json()["inbound"], json!(false));
}

#[test]
fn a_read_that_does_not_finish_exits_4_never_75() {
    // §FS-interfaces.4.4: a read that does not complete is never answered 75.
    let s = Session::new().started();
    let cursor = wait(&s, "").json()["cursor"].as_str().unwrap().to_owned();
    s.command(json!({"do": "read-fails", "what": "read of Sent"}));
    let ran = wait(&s, &cursor);
    assert_eq!(ran.code, 4, "{ran:?}");
    assert_eq!(ran.line(), "mail-sourcing: read of Sent did not finish");
    assert!(ran.out.is_empty(), "{ran:?}");
    assert_eq!(wait(&s, &cursor).code, 75, "the next complete read answers");
}
