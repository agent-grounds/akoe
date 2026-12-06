//! What reaches the caller and what reaches the log: a stale refusal quotes
//! the newer mail to ephor, which could read it anyway, while `akoed`'s log
//! carries no words, subject, address or message id across a read, a reply,
//! a refusal, a settle and a retirement (§FS-privacy.2.3).

use serde_json::json;

use super::world::{SUPPLIER, World, descriptor, find, to_owner};

#[test]
fn a_stale_refusal_quotes_the_newer_mail_to_ephor_and_the_log_names_nothing() {
    // §FS-privacy.2.3: the refusal prints the supplier's "€1,000"; the log records an outcome.
    let mut w = World::started();
    let offer = to_owner(
        "<o1@supplier.example.org>",
        SUPPLIER,
        "Seed potatoes",
        "€100 a crate.",
    );
    w.deliver("INBOX", &offer, "2026-12-01T09:00:00Z");
    let drafted_on = descriptor(find(&w.refresh(), "k1"));
    let newer = to_owner(
        "<o2@supplier.example.org>",
        SUPPLIER,
        "Re: Seed potatoes",
        "€1,000",
    )
    .in_reply_to("<o1@supplier.example.org>");
    w.deliver("INBOX", &newer, "2026-12-01T10:00:00Z");
    // A refresh fetches the newer mail, and the generation moves past the draft's.
    let fresh = descriptor(find(&w.refresh(), "k1"));
    let (code, answer) = w.reply(&drafted_on, "Deal at €100.");
    assert_eq!(
        (code, &answer["status"]),
        (0, &json!("refused")),
        "{answer}"
    );
    assert_eq!(
        answer["note"],
        "mail-me: stale: newer message from orders@supplier.example.org: \"€1,000\"; nothing sent"
    );
    assert!(w.peers.smtp.submissions().is_empty(), "nothing sent");
    assert_eq!(
        w.reply(&fresh, "Ten crates."),
        (0, json!({"status": "accepted"}))
    );
    assert_eq!(w.settle("k1").0, 0);
    assert_eq!(w.akoe(&["retire", "mail-me:k1"]).0, 0);
    w.d.stop().unwrap();
    let log = w.d.log();
    for content in [
        "€",
        "crate",
        "Seed potatoes",
        "Ten crates",
        "example.org",
        "supplier",
        "<o1@",
        "Archive",
    ] {
        assert!(
            !log.contains(content),
            "the log carries {content:?}:\n{log}"
        );
    }
}
