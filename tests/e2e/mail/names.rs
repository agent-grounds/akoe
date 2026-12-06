//! Mail threads and their ids: generic mail is threaded by `References` and
//! `In-Reply-To`, never by subject (§FS-names.2); each thread is issued an
//! opaque id (§FS-names.1.2) that never changes, a later-found parent joining
//! it as an alias (§FS-names.1.3), until an identity reset spells its epoch
//! after the key (§FS-names.4.3.1); and two issued ids found to be one thread
//! both stay, reporting the whole thread with one generation (§FS-names.1.4).

use akoe_testkit::Mail;
use serde_json::json;

use super::world::{OWNER, SUPPLIER, World, descriptor, find, ids, to_owner, words};

const BO: &str = "bo@example.com";

#[test]
fn a_suppliers_first_mail_is_issued_k1() {
    // §FS-names.1.2: no references; Akoe issues k1, and ephor shows row mail-me:k1.
    let w = World::started();
    w.deliver(
        "INBOX",
        &to_owner(
            "<a1@supplier.example.org>",
            SUPPLIER,
            "Seed potatoes",
            "Hello",
        ),
        "2026-12-01T09:00:00Z",
    );
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1"]);
    assert_eq!(answer[0]["threads"].as_array().unwrap().len(), 1);
}

#[test]
fn an_issued_id_spells_its_epoch_in_letters_as_a_spreadsheet_names_columns() {
    // §FS-names.4.3.1's example: k1b after one reset, k1z after the 25th, k1aa after the 26th.
    let w = World::started();
    let mail = to_owner(
        "<a1@supplier.example.org>",
        SUPPLIER,
        "Seed potatoes",
        "Hello",
    );
    w.deliver("INBOX", &mail, "2026-12-01T09:00:00Z");
    assert_eq!(ids(&w.refresh()), ["k1"]);
    let mut resets = 0;
    for (after, id) in [(1, "k1b"), (25, "k1z"), (26, "k1aa")] {
        while resets < after {
            let (c, _, err) = w.akoe_typed(&["reset-identity", "mail-me"], Some("mail-me\n"));
            assert_eq!(c, 0, "reset {}: {err}", resets + 1);
            resets += 1;
        }
        assert_eq!(ids(&w.refresh()), [id], "after reset {after}");
    }
}

#[test]
fn a_parent_found_later_joins_the_issued_id_and_the_row_keeps_its_key() {
    // §FS-names.1.3: C cites only B and is issued k1; B arrives citing A; the row stays k1.
    let w = World::started();
    let c = to_owner("<c3@supplier.example.org>", SUPPLIER, "Re: Crates", "Third")
        .in_reply_to("<b2@supplier.example.org>")
        .references("<b2@supplier.example.org>");
    w.deliver("INBOX", &c, "2026-12-01T09:00:00Z");
    let first = w.refresh();
    assert_eq!(ids(&first), ["k1"]);
    let b = to_owner(
        "<b2@supplier.example.org>",
        SUPPLIER,
        "Re: Crates",
        "Second",
    )
    .in_reply_to("<a1@supplier.example.org>")
    .references("<a1@supplier.example.org>");
    w.deliver("INBOX", &b, "2026-12-01T10:00:00Z");
    assert_eq!(ids(&w.refresh()), ["k1"]);
    let a = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "First");
    w.deliver("INBOX", &a, "2026-12-01T11:00:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1"], "no second row: {answer:#?}");
    assert_eq!(words(find(&answer, "k1")), ["Third", "Second", "First"]);
    // `akoe thread` finds the thread by its id under every form it has.
    let thread = w.akoe_json(&["thread", "--account", "mail-me", "k1"]);
    assert_eq!(thread["units"][0]["id"], "k1", "{thread:#}");
}

#[test]
fn a_reply_carrying_only_in_reply_to_joins_by_header_and_subjects_never_thread() {
    // §FS-names.2: threaded with <b2@example.org>; two unrelated "Order" mails stay two.
    let w = World::started();
    let order = Mail::new()
        .id("<b2@example.org>")
        .from(OWNER)
        .to(SUPPLIER)
        .subject("Order")
        .date("Tue, 01 Dec 2026 08:00:00 +0000")
        .text("Ten crates, please.");
    w.deliver("Sent", &order, "2026-12-01T08:00:00Z");
    let reply = to_owner(
        "<r9@supplier.example.org>",
        SUPPLIER,
        "Your delivery",
        "Friday",
    )
    .in_reply_to("<b2@example.org>");
    w.deliver("INBOX", &reply, "2026-12-01T09:00:00Z");
    for (n, from) in [(1, "ana@example.com"), (2, BO)] {
        let other = to_owner(&format!("<o{n}@example.com>"), from, "Order", "Unrelated");
        w.deliver("INBOX", &other, &format!("2026-12-01T1{n}:00:00Z"));
    }
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1", "k2", "k3"]);
    assert_eq!(
        words(find(&answer, "k1")),
        ["Ten crates, please.", "Friday"]
    );
    assert_eq!(words(find(&answer, "k2")), ["Unrelated"]);
    assert_eq!(words(find(&answer, "k3")), ["Unrelated"]);
}

#[test]
fn two_ids_found_to_be_one_thread_both_stay_and_cannot_send_twice() {
    // §FS-names.1.4: both rows carry all three mails; one operation for both.
    let w = World::started();
    let x = to_owner(
        "<x1@supplier.example.org>",
        SUPPLIER,
        "Crates",
        "Ten crates?",
    );
    let y = to_owner(
        "<y1@supplier.example.org>",
        SUPPLIER,
        "Crates",
        "Or twelve?",
    );
    w.deliver("INBOX", &x, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &y, "2026-12-01T09:05:00Z");
    let before = w.refresh();
    assert_eq!(ids(&before), ["k1", "k2"]);
    let drafted_on = descriptor(find(&before, "k2"));
    let joining = to_owner(
        "<z1@supplier.example.org>",
        SUPPLIER,
        "Re: Crates",
        "Either",
    )
    .references("<x1@supplier.example.org> <y1@supplier.example.org>");
    w.deliver("INBOX", &joining, "2026-12-01T09:10:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1", "k2"]);
    let (k1, k2) = (find(&answer, "k1"), find(&answer, "k2"));
    let all = ["Ten crates?", "Or twelve?", "Either"];
    assert_eq!(words(k1), all);
    assert_eq!(words(k2), all);
    let (d1, d2) = (descriptor(k1), descriptor(k2));
    assert_eq!(d1["generation"], d2["generation"], "one generation");
    let text = "Thanks, confirmed.";
    assert_eq!(w.reply(&d1, text), (0, json!({"status": "accepted"})));
    assert_eq!(w.reply(&d2, text), (0, json!({"status": "accepted"})));
    assert_eq!(w.peers.smtp.submissions().len(), 1, "sent once");
    // A draft made before the merge saw only one of the rows' mails.
    let (code, stale) = w.reply(&drafted_on, "Twelve, then.");
    assert_eq!((code, &stale["status"]), (0, &json!("refused")), "{stale}");
    let note = stale["note"].as_str().unwrap();
    assert!(
        note.contains("stale: found to be one thread with k1"),
        "{note}"
    );
    assert_eq!(w.peers.smtp.submissions().len(), 1);
    // `akoe thread` on either id names the other; attention says nothing of it.
    for (id, other) in [("k1", "k2"), ("k2", "k1")] {
        let thread = w.akoe_json(&["thread", "--account", "mail-me", id]);
        assert_eq!(thread["merged"][0]["id"], other, "{thread:#}");
    }
    assert_eq!(w.attention(), json!({"v": 1, "matters": []}));
}
