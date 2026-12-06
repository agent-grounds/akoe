//! The owner's own messages from other clients: a reply the owner sends from
//! the phone is read from Sent at the next refresh and reported as the
//! owner's, from any of the owner's identities (§FS-record.6.1,
//! §FS-names.4.2), wherever the configuration names them (§FS-names.4.2.1).

use akoe_testkit::{ImapConfig, Mail};

use super::world::{ALL_DELIVERED, SUPPLIER, World, find, messages_of, to_owner, words};

/// The owner with a second mail identity.
const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org", "owner@example.net"]
"#;

/// `akoe.toml` listing no `[identities]`: the owner's come from the accounts.
const UNLISTED: &str = r#"accounts = ["mail-me", "mail-biz"]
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

/// §FS-names.4.2.1: with no `[identities]`, mail-me's `[mail]` address, written in
/// capitals, and mail-biz's `identity` and address are all the owner's in mail-me's
/// threads, compared in lower case. mail-biz is declared and never paired, so it
/// reads nothing.
#[test]
fn the_owners_identities_are_every_accounts_own() {
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let me = w.account_file(ALL_DELIVERED).replace(
        "address = \"owner@example.org\"",
        "address = \"Owner@Example.org\"",
    );
    let biz = w
        .declared_file()
        .replace(
            "address = \"owner@example.org\"",
            "address = \"sourcing@example.com\"",
        )
        .replace(
            "network = \"mail\"\n",
            "network = \"mail\"\nidentity = \"owner@example.net\"\n",
        );
    w.d.write_config(UNLISTED, &[("mail-me", &me), ("mail-biz", &biz)])
        .unwrap();
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    w.d.start().unwrap();
    assert_eq!(mine(find(&w.refresh(), "k1")), [false]);
    let mut refs = String::from("<a1@supplier.example.org>");
    for (n, from) in [
        "OWNER@example.org",
        "Owner@EXAMPLE.net",
        "Sourcing@Example.com",
    ]
    .iter()
    .enumerate()
    {
        let id = format!("<p{n}@example.org>");
        let reply = Mail::new()
            .id(&id)
            .from(from)
            .to(SUPPLIER)
            .subject("Re: Crates")
            .in_reply_to(&refs)
            .references(&refs)
            .text("Ten.");
        w.deliver("Sent", &reply, &format!("2026-12-01T1{n}:00:00Z"));
        refs = id;
    }
    assert_eq!(mine(find(&w.refresh(), "k1")), [false, true, true, true]);
}
