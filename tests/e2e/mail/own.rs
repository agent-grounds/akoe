//! The owner's own messages from other clients: a reply the owner sends from
//! the phone is read from Sent at the next refresh and reported as the
//! owner's, from any of the owner's identities (§FS-record.6.1,
//! §FS-names.4.2).

use akoe_testkit::{ImapConfig, Mail};

use super::world::{ALL_DELIVERED, SUPPLIER, World, find, messages_of, to_owner, words};

/// The owner with a second mail identity.
const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org", "owner@example.net"]
"#;

fn mine(c: &serde_json::Value) -> Vec<bool> {
    messages_of(c)
        .iter()
        .map(|m| m["mine"].as_bool().unwrap())
        .collect()
}

#[test]
fn a_reply_sent_from_the_phone_is_reported_as_the_owners() {
    // §FS-record.6.1: the next refresh reports the reply with mine: true.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    w.configure_main(MAIN, ALL_DELIVERED);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    w.d.start().unwrap();
    let before = w.refresh();
    assert_eq!(
        mine(find(&before, "k1")),
        [false],
        "the supplier wrote last"
    );
    let phone = |id: &str, from: &str, words: &str, refs: &str| {
        Mail::new()
            .id(id)
            .from(from)
            .to(SUPPLIER)
            .subject("Re: Crates")
            .in_reply_to(refs)
            .references(refs)
            .text(words)
    };
    let reply = phone(
        "<p1@example.org>",
        "owner@example.org",
        "Ten.",
        "<a1@supplier.example.org>",
    );
    w.deliver("Sent", &reply, "2026-12-01T10:00:00Z");
    let after = w.refresh();
    let k1 = find(&after, "k1");
    assert_eq!(words(k1), ["How many?", "Ten."]);
    assert_eq!(mine(k1), [false, true]);
    // From the owner's other identity, too.
    let more = phone(
        "<p2@example.net>",
        "owner@example.net",
        "Or twelve.",
        "<p1@example.org>",
    );
    w.deliver("Sent", &more, "2026-12-01T11:00:00Z");
    let k1 = w.refresh();
    let k1 = find(&k1, "k1");
    assert_eq!(mine(k1), [false, true, true]);
    assert_eq!(messages_of(k1)[2]["author"], "owner@example.net");
}
