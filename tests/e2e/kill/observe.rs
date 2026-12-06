//! A refresh of the synthetic IMAP account killed half way through its read:
//! ephor's `messages` gets no answer, never a partial one, and the read
//! changed nothing at the server. After the restart the next refresh reads
//! the whole scope again and records the supplier's new mail once, so a draft
//! made before it is refused as stale and nothing is sent; a program's
//! `akoe wait` killed the same way is never told nothing is new
//! (§FS-record.1.2, §FS-record.5, §FS-sending.5.3, §FS-interfaces.4.4).

use serde_json::json;

use super::{KILL_AT, MailWorld, Run, akoe, died, forge_messages, forge_reply};

#[test]
fn a_read_killed_half_way_is_no_answer_and_the_next_read_records_it_once() {
    // §FS-record.1.2: a partial read is never answered as complete.
    let mut w = MailWorld::new();
    w.supplier_mail("<o1@supplier.example.org>", 0, "How many crates?");
    w.d.start().unwrap();
    let first = forge_messages(&w.d, "mail-me");
    assert_eq!(first.code, 0, "{first:?}");
    let draft = first.out[0]["threads"][0]["reply"].clone();
    assert_eq!(draft["generation"], 1, "{first:?}");
    w.d.stop().unwrap();
    w.supplier_mail_in_thread(
        "<o2@supplier.example.org>",
        "<o1@supplier.example.org>",
        5,
        "Or twelve?",
    );
    w.d.start_with(&[(KILL_AT, "mid-observe")]).unwrap();
    let killed = forge_messages(&w.d, "mail-me");
    assert_eq!(killed.code, 69, "{killed:?}");
    assert!(killed.err.contains("connection closed"), "{killed:?}");
    died(&mut w.d, "mid-observe");
    // §FS-record.5: reading marked nothing at the server.
    let log = w.peers.imap.log();
    assert!(log.count("EXAMINE") >= 2, "{:?}", log.lines());
    assert_eq!(
        (log.count("SELECT"), log.count("STORE")),
        (0, 0),
        "{:?}",
        log.lines()
    );
    w.d.start().unwrap();
    let next = forge_messages(&w.d, "mail-me");
    assert_eq!(next.code, 0, "{next:?}");
    let units = next.out.as_array().unwrap();
    assert_eq!(units.len(), 1, "{next:?}");
    assert_eq!(units[0]["id"], "k1");
    let thread = &units[0]["threads"][0];
    let words: Vec<&str> = thread["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["text"].as_str().unwrap().trim_end())
        .collect();
    assert_eq!(
        words,
        ["How many crates?", "Or twelve?"],
        "each message once"
    );
    assert_eq!(
        thread["reply"]["generation"], 2,
        "the new mail moved it once"
    );
    // §FS-sending.5.3: the draft made before the new mail is stale.
    let late = forge_reply(&w.d, "mail-me", &draft, "Ten crates, please.");
    let stale = json!({"status": "refused", "note": "mail-me: stale: newer message from \
        orders@supplier.example.org: \"Or twelve?\"; nothing sent"});
    assert_eq!((late.code, &late.out), (0, &stale), "{late:?}");
    assert_eq!(w.submissions(), 0);
    let log = w.peers.imap.log();
    assert_eq!(
        (log.count("SELECT"), log.count("STORE")),
        (0, 0),
        "{:?}",
        log.lines()
    );
}

/// `akoe wait` on `mail-me` after `cursor`.
fn wait(w: &MailWorld, cursor: &str) -> Run {
    akoe(&w.d, &["wait", "--account", "mail-me", "--after", cursor])
}

#[test]
fn a_wait_killed_half_way_is_never_nothing_new_and_the_next_wait_finds_the_mail() {
    // §FS-interfaces.4.4: a read that does not complete is never answered 75.
    let mut w = MailWorld::new();
    w.supplier_mail("<o1@supplier.example.org>", 0, "How many crates?");
    w.d.start().unwrap();
    let first = wait(&w, "");
    assert_eq!(first.code, 0, "{first:?}");
    let cursor = first.out["cursor"].as_str().unwrap().to_owned();
    w.d.stop().unwrap();
    w.supplier_mail_in_thread(
        "<o2@supplier.example.org>",
        "<o1@supplier.example.org>",
        5,
        "Or twelve?",
    );
    w.d.start_with(&[(KILL_AT, "mid-observe")]).unwrap();
    let killed = wait(&w, &cursor);
    assert_eq!(killed.code, 69, "Akoe stopped running: {killed:?}");
    died(&mut w.d, "mid-observe");
    w.d.start().unwrap();
    let next = wait(&w, &cursor);
    assert_eq!(next.code, 0, "{next:?}");
    assert_eq!(next.out["inbound"], true, "{next:?}");
    assert_eq!(next.out["conversations"], json!(["k1"]), "{next:?}");
    let quiet = wait(&w, next.out["cursor"].as_str().unwrap());
    assert_eq!(quiet.code, 75, "{quiet:?}");
}
