//! Retirement on mail: `akoe retire` on ephor's row key takes the thread out
//! of the next answer and changes nothing at the server; the owner's own
//! later message leaves it retired, and a new inbound message brings it back
//! whole under the same id; a thread deleted from the server leaves the
//! answer without any act (§FS-record.4.1).

use akoe_testkit::Mail;

use super::world::{OWNER, SUPPLIER, World, from_now, ids, to_owner, words};

#[test]
fn a_retired_thread_leaves_the_answer_until_someone_else_writes_in_it() {
    // §FS-record.4.1: retirement is a person's act on one unit, undone by an inbound change.
    let w = World::started();
    let first = to_owner(
        "<a1@supplier.example.org>",
        SUPPLIER,
        "Crates",
        "Ten crates?",
    );
    let uid = w.deliver("INBOX", &first, "2026-12-01T09:00:00Z");
    let other = to_owner("<b1@example.com>", "bo@example.com", "Sunday", "Lunch?");
    w.deliver("INBOX", &other, "2026-12-01T09:30:00Z");
    assert_eq!(ids(&w.refresh()), ["k1", "k2"]);
    let (code, out, err) = w.akoe(&["retire", "mail-me:k1"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(ids(&w.refresh()), ["k2"]);
    let thread = w.akoe_json(&["thread", "--account", "mail-me", "k1"]);
    assert_eq!(thread["units"][0]["retired"], true, "{thread:#}");
    // Nothing changed in the remote mailbox.
    let held = w.peers.imap.folder("INBOX").unwrap();
    assert!(
        held.messages
            .iter()
            .any(|m| m.uid == uid && m.flags.is_empty())
    );
    let log = w.peers.imap.log();
    for act in [
        "SELECT",
        "STORE",
        "UID STORE",
        "UID MOVE",
        "EXPUNGE",
        "APPEND",
    ] {
        assert_eq!(log.count(act), 0, "{act} in {:?}", log.lines());
    }
    // The owner's own answer, from another client, is no inbound change.
    let own = Mail::new()
        .id("<o1@example.org>")
        .from(OWNER)
        .to(SUPPLIER)
        .subject("Re: Crates")
        .in_reply_to("<a1@supplier.example.org>")
        .text("Ten.");
    w.deliver("Sent", &own, "2026-12-01T10:00:00Z");
    assert_eq!(ids(&w.refresh()), ["k2"], "still retired");
    // The supplier writes again: k1 comes back, whole, under its id.
    let again = to_owner(
        "<a2@supplier.example.org>",
        SUPPLIER,
        "Re: Crates",
        "Shipped.",
    )
    .in_reply_to("<o1@example.org>")
    .references("<a1@supplier.example.org> <o1@example.org>");
    w.deliver("INBOX", &again, &from_now(0));
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1", "k2"]);
    let k1 = answer.iter().find(|c| c["id"] == "k1").unwrap();
    assert_eq!(words(k1), ["Ten crates?", "Ten.", "Shipped."]);
}

#[test]
fn a_thread_deleted_from_the_server_leaves_the_answer() {
    // §FS-record.4.1: mail is read from the server, so a deleted thread is no longer reported.
    let w = World::started();
    let first = to_owner(
        "<a1@supplier.example.org>",
        SUPPLIER,
        "Crates",
        "Ten crates?",
    );
    let uid = w.deliver("INBOX", &first, "2026-12-01T09:00:00Z");
    let other = to_owner("<b1@example.com>", "bo@example.com", "Sunday", "Lunch?");
    w.deliver("INBOX", &other, "2026-12-01T09:30:00Z");
    assert_eq!(ids(&w.refresh()), ["k1", "k2"]);
    w.peers.imap.expunge("INBOX", uid);
    assert_eq!(ids(&w.refresh()), ["k2"]);
}
