//! The thread generation on the real mail adapter: a reply the owner sends
//! from the phone, which the phone's client files in Sent, advances the
//! generation once, the first time a read observes it, however many folders
//! hold it; a draft ephor made before it is refused stale naming that
//! message, even where it is not the thread's newest, and typed again it goes
//! (§FS-sending.4, §FS-sending.5.3, §FS-sending.5.5).

use akoe_testkit::Mail;
use serde_json::{Value, json};

use super::world::{OWNER, SUPPLIER, World, descriptor, find, messages_of, to_owner};

const H: &str = "<h@supplier.example.org>";
const PHONE: &str = "<p1@example.org>";

/// The refusal of a draft older than the phone's reply.
const STALE: &str = "mail-me: stale: newer message from owner@example.org: \
                     \"Can you deliver by Friday?\"; nothing sent";

/// The supplier's offer H, read by ephor's refresh: the draft's descriptor,
/// at generation 1.
fn offer(w: &World) -> Value {
    let h = to_owner(H, SUPPLIER, "Seed potatoes", "€100 for the lot.");
    w.deliver("INBOX", &h, "2026-12-01T09:00:00Z");
    let draft = descriptor(find(&w.refresh(), "k1"));
    assert_eq!(draft["generation"], 1, "{draft}");
    draft
}

/// The owner's reply to H from the phone, written at ten.
fn from_the_phone() -> Mail {
    Mail::new()
        .id(PHONE)
        .from(OWNER)
        .to(SUPPLIER)
        .subject("Re: Seed potatoes")
        .date("Tue, 01 Dec 2026 10:00:00 +0000")
        .in_reply_to(H)
        .references(H)
        .text("Can you deliver by Friday?")
}

/// `k1`'s descriptor as ephor's refresh reads it, its generation checked.
fn refreshed(w: &World, generation: u64) -> Value {
    let target = descriptor(find(&w.refresh(), "k1"));
    assert_eq!(target["generation"], generation, "{target}");
    target
}

/// `akoe-forge reply` of the €100 draft on `draft`, refused naming the
/// phone's reply, with nothing submitted.
fn refused_naming_the_phone(w: &World, draft: &Value) {
    let refused = json!({"status": "refused", "note": STALE});
    assert_eq!(w.reply(draft, "I accept €100"), (0, refused));
    assert_eq!(
        w.peers.smtp.log().count("MAIL FROM"),
        0,
        "nothing submitted"
    );
}

#[test]
fn a_reply_from_the_phone_makes_an_older_draft_stale_naming_it() {
    // §FS-sending.4's first bullet: "including the owner's own from other clients".
    let w = World::started();
    let draft = offer(&w);
    w.deliver("Sent", &from_the_phone(), "2026-12-01T10:00:00Z");
    let rows = w.refresh();
    let k1 = find(&rows, "k1");
    assert_eq!(messages_of(k1)[1]["mine"], true, "{k1:#}");
    let typed = descriptor(k1);
    assert_eq!(typed["generation"], 2, "{typed}");
    // Once, the first time it is observed: the next read moves nothing.
    refreshed(&w, 2);
    // §FS-sending.5.3: the refusal names the phone's reply, by its author and words.
    refused_naming_the_phone(&w, &draft);
    // §FS-sending.5.5: no override; typed again on the fresh descriptor, it goes.
    let (code, answer) = w.reply(&typed, "I accept €100");
    assert_eq!((code, answer), (0, json!({"status": "accepted"})));
    let sent = w.peers.smtp.submissions();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].rcpt_to, [SUPPLIER], "{sent:?}");
    let data = String::from_utf8_lossy(&sent[0].data);
    assert!(data.contains(&format!("In-Reply-To: {PHONE}")), "{data}");
}

#[test]
fn a_reply_from_the_phone_in_two_folders_counts_once() {
    // §FS-sending.4: "once, the first time it is observed", wherever the server holds it.
    let w = World::started();
    let draft = offer(&w);
    // The owner copied the reply to themselves, so INBOX holds it beside Sent.
    let reply = from_the_phone().cc(OWNER);
    w.deliver("Sent", &reply, "2026-12-01T10:00:00Z");
    w.deliver("INBOX", &reply, "2026-12-01T10:00:01Z");
    let rows = w.refresh();
    assert_eq!(messages_of(find(&rows, "k1")).len(), 2, "{rows:#?}");
    refreshed(&w, 2);
    // Settled, both copies move to the archive, where a read finds them again.
    let (code, out, err) = w.settle("k1");
    assert_eq!((code, out.trim()), (0, "{}"), "{err}");
    refreshed(&w, 2);
    refused_naming_the_phone(&w, &draft);
}

#[test]
fn a_reply_from_the_phone_filed_late_is_named_though_not_the_newest() {
    // §FS-sending.5.3: "What moved need not be the thread's newest message."
    let w = World::started();
    let h = to_owner(H, SUPPLIER, "Seed potatoes", "€100 for the lot.");
    w.deliver("INBOX", &h, "2026-12-01T09:00:00Z");
    let n = to_owner(
        "<n@supplier.example.org>",
        SUPPLIER,
        "Re: Seed potatoes",
        "Or €90.",
    )
    .date("Tue, 01 Dec 2026 12:00:00 +0000")
    .in_reply_to(H)
    .references(H);
    w.deliver("INBOX", &n, "2026-12-01T12:00:00Z");
    let draft = refreshed(&w, 2);
    // The phone was offline at ten; its client files the reply at its own date
    // after the supplier's noon mail was read.
    w.deliver("Sent", &from_the_phone(), "2026-12-01T10:00:00Z");
    let rows = w.refresh();
    let k1 = find(&rows, "k1");
    assert_eq!(messages_of(k1)[2]["text"], "Or €90.\r\n", "{k1:#}");
    assert_eq!(descriptor(k1)["generation"], 3, "{k1:#}");
    refused_naming_the_phone(&w, &draft);
}
