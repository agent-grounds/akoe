//! Rooms on mail: a thread in no label room is direct, with no room and
//! `"reasons": []` whoever it is addressed to (§FS-names.3.2); a label the
//! sender applies with `akoe send --label` makes its thread a room, read
//! from Akoe's own record with no label act at the server, set by the first
//! such operation, and carrying the owner's part in it as reasons, while the
//! project that sent stays provenance (§FS-names.3.3, §FS-names.3.2,
//! §FS-names.3.4).

use akoe_testkit::Mail;
use serde_json::{Value, json};

use super::world::{OWNER, SUPPLIER, World, descriptor, find, from_now, ids, to_owner, words};

/// The reasons of `c`, sorted.
fn reasons(c: &Value) -> Vec<String> {
    let mut out: Vec<String> = c["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap().to_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn a_thread_in_no_label_room_is_direct_whoever_it_is_addressed_to() {
    // §FS-names.3.2: To, Cc or neither, and one the owner started: no room, "reasons": [].
    let w = World::started();
    let to = to_owner("<f1@example.com>", "ana@example.com", "Sunday", "Lunch?");
    let cc = Mail::new()
        .id("<f2@example.com>")
        .from("bo@example.com")
        .to("cy@example.com")
        .cc(OWNER)
        .subject("Tickets")
        .text("Two left.");
    let neither = Mail::new()
        .id("<f3@example.com>")
        .from("cy@example.com")
        .to("list@example.com")
        .subject("Notes")
        .text("Attached.");
    let started = Mail::new()
        .id("<f4@example.org>")
        .from(OWNER)
        .to("ana@example.com")
        .subject("Plans")
        .text("Are you free?");
    w.deliver("INBOX", &to, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &cc, "2026-12-01T09:01:00Z");
    w.deliver("INBOX", &neither, "2026-12-01T09:02:00Z");
    w.deliver("Sent", &started, "2026-12-01T09:03:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1", "k2", "k3", "k4"]);
    for c in &answer {
        assert!(c.get("room").is_none(), "{c:#}");
        assert_eq!(c["reasons"], json!([]), "{c:#}");
    }
}

#[test]
fn a_label_the_sender_applies_puts_the_thread_and_the_reply_in_its_room() {
    // §FS-names.3.3: lead 12's first mail with --label suppliers; the reply carries no label.
    let w = World::started();
    let lead = [
        "--to",
        SUPPLIER,
        "--subject",
        "Lead 12",
        "--label",
        "suppliers",
    ];
    let (code, sent) = w.send("lead-12", "Can you quote 40 crates?", &lead);
    assert_eq!(code, 0, "{sent}");
    let submitted = w.peers.smtp.submissions();
    assert_eq!(submitted.len(), 1);
    let data = String::from_utf8_lossy(&submitted[0].data).into_owned();
    let id = data
        .lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .expect("the mail carries its Message-ID")
        .trim()
        .to_owned();
    let reply = to_owner(
        "<q1@supplier.example.org>",
        SUPPLIER,
        "Re: Lead 12",
        "€4 a crate.",
    )
    .in_reply_to(&id)
    .references(&id);
    w.deliver("INBOX", &reply, &from_now(60));
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1"]);
    let k1 = find(&answer, "k1");
    assert_eq!(k1["room"], "mail:owner@example.org/label/suppliers");
    assert_eq!(words(k1).last().map(String::as_str), Some("€4 a crate."));
    // The owner wrote its first message, and the supplier's reply names the owner in To.
    assert_eq!(reasons(k1), ["authored", "in-thread", "mentioned"]);
    // §FS-names.3.4: the label places the thread; the project that sent is provenance only.
    assert!(!k1.to_string().contains("crop-warden"), "{k1}");
    let thread = w.akoe_json(&["thread", "--account", "mail-me", "k1"]);
    assert_eq!(
        thread["units"][0]["messages"][0]["as"], "crop-warden",
        "{thread:#}"
    );
    // A later operation with another label does not move the thread.
    let file = w.d.home().join("again.txt");
    std::fs::write(&file, "Forty, then.").unwrap();
    let target = descriptor(k1).to_string();
    let (code, out, err) = w.akoe(&[
        "send",
        "--account",
        "mail-me",
        "--as",
        "crop-warden",
        "--key",
        "lead-12b",
        "--reply-to",
        &target,
        "--label",
        "growers",
        "--body-file",
        file.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{out}{err}");
    let again = w.refresh();
    assert_eq!(
        find(&again, "k1")["room"],
        "mail:owner@example.org/label/suppliers"
    );
    // The room is Akoe's record, never a label act at the server.
    let log = w.peers.imap.log();
    assert_eq!(
        log.count("STORE") + log.count("UID STORE"),
        0,
        "{:?}",
        log.lines()
    );
    assert!(log.lines().iter().all(|l| !l.contains("X-GM-LABELS")));
}

#[test]
fn a_label_holding_a_line_break_is_refused_and_nothing_is_sent() {
    // §FS-interfaces.4.1.1: a label with a control character admits nothing.
    let w = World::started();
    let lead = [
        "--to",
        SUPPLIER,
        "--subject",
        "Lead 12",
        "--label",
        "Leads\r\nA1 UID MOVE 1:* Trash\r\nX",
    ];
    let (code, out) = w.send("lead-12", "Can you quote 40 crates?", &lead);
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        out["stderr"],
        "mail-me: refused: cannot render the message: the label holds a control character"
    );
    assert!(w.peers.smtp.submissions().is_empty());
    assert_eq!(w.peers.imap.log().count("UID MOVE"), 0);
}

#[test]
fn an_empty_label_is_refused_and_nothing_is_sent() {
    // §FS-interfaces.4.5: an empty label names no room, so it admits nothing.
    let w = World::started();
    let lead = ["--to", SUPPLIER, "--subject", "Lead 12", "--label", ""];
    let (code, out) = w.send("lead-12", "Can you quote 40 crates?", &lead);
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        out["stderr"],
        "mail-me: refused: cannot render the message: the label is empty"
    );
    assert!(w.peers.smtp.submissions().is_empty());
    // The key is free: the same lead without the label goes out once.
    let lead = ["--to", SUPPLIER, "--subject", "Lead 12"];
    let (code, out) = w.send("lead-12", "Can you quote 40 crates?", &lead);
    assert_eq!(code, 0, "{out}");
    assert_eq!(w.peers.smtp.submissions().len(), 1);
}
