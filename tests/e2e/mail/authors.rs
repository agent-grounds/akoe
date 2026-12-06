//! A mail's author is reported by its `From` address, in lower case, with the
//! display name beside it as `author_name` (§FS-names.4.4), one whose quoted
//! local part holds a space with the space in hex, and a mail with no `From`
//! Akoe can read an address from as `(no-from)`, which names no one, so a
//! reply to it is refused (§FS-names.4.4.1, §FS-sending.11.1).

use akoe_testkit::Mail;
use serde_json::json;

use super::world::{OWNER, World, descriptor, find, ids, messages_of};

#[test]
fn a_mail_author_is_its_address_in_lower_case_with_its_name_beside_it() {
    // §FS-names.4.4: "the address, in lower case: `orders@supplier.example.org`".
    let w = World::started();
    let bo = Mail::new()
        .id("<b1@supplier.example.org>")
        .from("Bo Ek <Orders@Supplier.Example.org>")
        .to(OWNER)
        .subject("Crates")
        .text("Ten crates.");
    w.deliver("INBOX", &bo, "2026-12-01T09:00:00Z");
    let answer = w.refresh();
    let m = &messages_of(find(&answer, "k1"))[0];
    assert_eq!(m["author"], "orders@supplier.example.org", "{m}");
    assert_eq!(m["author_name"], "Bo Ek", "{m}");
    assert_eq!(m["mine"], false, "{m}");
}

#[test]
fn a_mail_with_no_from_address_is_reported_as_no_from() {
    // §FS-names.4.4.1: no `From`, or one with no address in it, is `(no-from)`, mine: false.
    let w = World::started();
    let none = Mail::new()
        .id("<n1@supplier.example.org>")
        .to(OWNER)
        .subject("Crates")
        .text("No From.");
    let unreadable = Mail::new()
        .id("<n2@supplier.example.org>")
        .from("Orders Desk")
        .to(OWNER)
        .subject("Crates again")
        .text("No address.");
    w.deliver("INBOX", &none, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &unreadable, "2026-12-01T09:01:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1", "k2"]);
    for id in ["k1", "k2"] {
        let m = &messages_of(find(&answer, id))[0];
        assert_eq!(m["author"], "(no-from)", "{m}");
        assert_eq!(m["mine"], false, "{m}");
    }
}

#[test]
fn a_reply_to_a_no_from_mail_is_refused_and_nothing_is_sent() {
    // §FS-names.4.4.1: `(no-from)` "names no one"; §FS-sending.11.1: "a reply to it is refused
    // the same way, never sent to its other recipients alone".
    let w = World::started();
    let desk = Mail::new()
        .id("<n2@supplier.example.org>")
        .from("Orders Desk")
        .to(OWNER)
        .cc("Bo <bo@example.com>")
        .subject("Crates")
        .text("Confirm the order?");
    w.deliver("INBOX", &desk, "2026-12-01T09:00:00Z");
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    assert_eq!(messages_of(k1)[0]["author"], "(no-from)");
    let note = "mail-me: cannot render the message: the sender's address does not parse; \
                nothing sent";
    assert_eq!(
        w.reply(&descriptor(k1), "Thanks, confirmed."),
        (0, json!({"status": "refused", "note": note}))
    );
    assert!(w.peers.smtp.submissions().is_empty());
}

#[test]
fn a_quoted_local_part_with_a_space_is_its_author_and_a_reply_goes_to_it() {
    // §FS-names.4.4.1: reported as `"bo%20smith"@supplier.example.org`; "a `From` of
    // `"Bo Smith"@supplier.example.org` is answered at `"bo smith"@supplier.example.org`".
    let w = World::started();
    let bo = Mail::new()
        .id("<q1@supplier.example.org>")
        .from("\"Bo Smith\"@supplier.example.org")
        .to(OWNER)
        .subject("Crates")
        .text("Ten crates.");
    w.deliver("INBOX", &bo, "2026-12-01T09:00:00Z");
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    let m = &messages_of(k1)[0];
    assert_eq!(m["author"], "\"bo%20smith\"@supplier.example.org", "{m}");
    assert!(m["author_name"].is_null(), "{m}");
    let (code, sent) = w.reply(&descriptor(k1), "Thanks, confirmed.");
    assert_eq!((code, &sent["status"]), (0, &json!("accepted")), "{sent}");
    let sent = &w.peers.smtp.submissions()[0];
    assert_eq!(sent.rcpt_to, ["\"bo smith\"@supplier.example.org"]);
    let data = String::from_utf8_lossy(&sent.data);
    assert!(
        data.contains("\r\nTo: \"bo smith\"@supplier.example.org\r\n"),
        "{data}"
    );
}
