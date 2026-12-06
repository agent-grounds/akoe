//! A mail's author is reported by its `From` address, in lower case, with the
//! display name beside it as `author_name` (§FS-names.4.4), and a mail with
//! no `From` Akoe can read an address from as `(no-from)`, which names no
//! one (§FS-names.4.4.1).

use akoe_testkit::Mail;

use super::world::{OWNER, World, find, ids, messages_of};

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
