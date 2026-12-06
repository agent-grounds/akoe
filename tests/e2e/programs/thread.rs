//! `akoe thread` against the built `akoed`: the example of §FS-interfaces.4.2,
//! a reply through the descriptor it prints, and its exits, before the first
//! observation included (§FS-interfaces.4.2.1).

use serde_json::{Value, json};

use super::{ACCOUNT, OWNER, SUPPLIER, Session, mail, mailbox};

/// The supplier's answer to the mail `sent`, threaded by its `In-Reply-To`.
fn answered(s: &Session, sent: &str) {
    let mut own = mail(sent, OWNER, SUPPLIER, "2026-12-01T09:00:00Z", "");
    own["words"] = json!("Two sacks of Agria, delivered Friday?");
    let reply = mail(
        "<o2@supplier.example.org>",
        SUPPLIER,
        OWNER,
        "2026-12-03T10:00:00Z",
        "Friday works. Two sacks at 40 each.",
    );
    s.command(mailbox(
        &[sent, "<o2@supplier.example.org>"],
        vec![own, reply],
    ));
}

#[test]
fn thread_shows_the_reply_threaded_with_the_send_and_the_descriptor_to_answer_it() {
    // §FS-interfaces.4.2's example: two days after lead 12's first mail.
    let s = Session::new().started();
    let ran = s.send_lead(
        "lead-12-outreach-1",
        "Two sacks of Agria, delivered Friday?",
    );
    assert_eq!(ran.code, 0, "{ran:?}");
    let k = ran.json()["conversation"].as_str().unwrap().to_owned();
    answered(&s, &s.submitted_ids()[0]);
    let poll = s.akoe(&["wait", "--account", ACCOUNT, "--after", ""]);
    assert_eq!(poll.code, 0, "{poll:?}");
    let thread = s.akoe(&["thread", "--account", ACCOUNT, &k]);
    assert_eq!(thread.code, 0, "{thread:?}");
    assert_eq!(thread.out.lines().count(), 1, "one JSON line: {thread:?}");
    let t = thread.json();
    assert_eq!(t["conversation"], json!(k));
    let units = t["units"].as_array().unwrap();
    assert_eq!(units.len(), 1, "a mail thread is one unit: {t}");
    let messages = units[0]["messages"].as_array().unwrap();
    let texts: Vec<&str> = messages
        .iter()
        .map(|m| m["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        [
            "Two sacks of Agria, delivered Friday?",
            "Friday works. Two sacks at 40 each."
        ],
        "the words are read from the server: {t}"
    );
    // The message Akoe sent names its operation and the project, as provenance only.
    assert_eq!(messages[0]["mine"], json!(true));
    assert_eq!(messages[0]["operation"], json!(1), "{t}");
    assert_eq!(messages[0]["as"], json!("crop-warden"), "{t}");
    assert_eq!(messages[1]["author"], json!(SUPPLIER));
    assert!(messages[1].get("operation").is_none(), "{t}");
    let descriptor = units[0]["reply"].clone();
    assert!(
        descriptor.is_object(),
        "the descriptor to pass to --reply-to: {t}"
    );
    // crop-warden answers through it; the reply goes into the same conversation.
    let text = descriptor.to_string();
    let reply = s.send(
        "lead-12-outreach-2",
        &["--reply-to", &text],
        "Agreed, two sacks on Friday.",
    );
    assert_eq!(reply.code, 0, "{reply:?}");
    assert_eq!(reply.json()["conversation"], json!(k));
    assert_eq!(reply.json()["outcome"], json!("accepted"));
    assert_eq!(s.submissions(), 2);
}

#[test]
fn thread_exits_5_for_a_conversation_akoe_never_issued_and_4_when_the_read_fails() {
    // §FS-interfaces.4: 5 no such conversation; §FS-interfaces.4.2: 4 when the read cannot finish.
    // §FS-interfaces.4.2.1: before the first observation even k1, on the server, is unknown.
    let s = Session::new();
    s.command(mailbox(
        &["<o1@supplier.example.org>"],
        vec![mail(
            "<o1@supplier.example.org>",
            SUPPLIER,
            OWNER,
            "2026-12-01T08:00:00Z",
            "How many sacks?",
        )],
    ));
    let s = s.started();
    let unobserved = s.akoe(&["thread", "--account", ACCOUNT, "k1"]);
    assert_eq!(unobserved.code, 5, "{unobserved:?}");
    assert!(unobserved.out.is_empty(), "{unobserved:?}");
    assert_eq!(
        s.akoe(&["wait", "--account", ACCOUNT, "--after", ""]).code,
        0
    );
    let missing = s.akoe(&["thread", "--account", ACCOUNT, "k9"]);
    assert_eq!(missing.code, 5, "{missing:?}");
    assert!(missing.line().starts_with("mail-sourcing: "), "{missing:?}");
    assert!(missing.out.is_empty());
    s.command(json!({"do": "read-fails", "what": "read of INBOX"}));
    let failed = s.akoe(&["thread", "--account", ACCOUNT, "k1"]);
    assert_eq!(failed.code, 4, "{failed:?}");
    assert_eq!(failed.line(), "mail-sourcing: read of INBOX did not finish");
    let thread: Value = s.akoe(&["thread", "--account", ACCOUNT, "k1"]).json();
    assert_eq!(
        thread["units"][0]["messages"][0]["text"],
        json!("How many sacks?")
    );
}
