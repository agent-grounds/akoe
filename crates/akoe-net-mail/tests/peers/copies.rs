//! Which copy speaks for a message the server holds more than once: the
//! owner's own message is reported from its copy in Sent, or else from a copy
//! whose `From` is one of the owner's identities, never from a copy a list
//! sent back under the same `Message-ID` with its `From` rewritten
//! (§AR-networks.4.1, §FS-record.6.1).

use akoe_model::scope::MailSelection;
use akoe_testkit::Mail;

use crate::common::{World, changes, observe_fresh, scope};

/// The owner's post to the growers' list, as the owner's client wrote it.
fn post(from: &str) -> Mail {
    Mail::new()
        .id("<o9@example.org>")
        .from(from)
        .to("growers@lists.example.org")
        .subject("Seed swap Saturday")
        .date("Thu, 12 Nov 2026 08:00:00 +0000")
        .text("Bring your spare seed potatoes.")
}

/// The list's copy of the post: the same `Message-ID`, its `From` rewritten
/// for DMARC, a subject tag and a footer.
fn list_copy() -> Vec<u8> {
    Mail::new()
        .id("<o9@example.org>")
        .from("Owner via Growers <growers@lists.example.org>")
        .to("growers@lists.example.org")
        .subject("[Growers] Seed swap Saturday")
        .date("Thu, 12 Nov 2026 08:00:03 +0000")
        .header("List-Post", "<mailto:growers@lists.example.org>")
        .text("Bring your spare seed potatoes.\n-- \nGrowers list footer")
        .build()
}

#[tokio::test]
async fn the_owners_post_is_read_from_its_own_copy_not_the_lists() {
    // The owner's copy in Sent, or, with no Sent copy, one From the owner in Archive.
    for (folder, from) in [
        ("Sent", "owner@example.org"),
        ("Archive", "Owner <owner@example.org>"),
    ] {
        let w = World::new().await;
        w.imap.deliver("INBOX", list_copy(), "2026-11-12T08:00:04Z");
        w.imap
            .deliver(folder, post(from).build(), "2026-11-12T08:00:01Z");
        let o = observe_fresh(&w, &scope(Some("2026-11-05"), MailSelection::Filtered))
            .await
            .unwrap_or_else(|e| panic!("{folder}: {e}"));
        assert_eq!(o.conversations.len(), 1, "{folder}");
        let c = &o.conversations[0];
        assert_eq!(c.messages.len(), 1, "{folder}: one message, two copies");
        let m = &c.messages[0];
        assert_eq!(m.author.as_str(), "owner@example.org", "{folder}");
        assert_eq!(
            m.words.as_deref().map(str::trim),
            Some("Bring your spare seed potatoes."),
            "{folder}"
        );
        assert_eq!(m.sent_at.to_string(), "2026-11-12T08:00:00Z", "{folder}");
        assert_eq!(
            m.received_at.unwrap().to_string(),
            "2026-11-12T08:00:01Z",
            "{folder}"
        );
        assert_ne!(m.author_name.as_deref(), Some("Owner via Growers"));
        assert_eq!(
            c.venue.name.as_deref(),
            Some("Seed swap Saturday"),
            "{folder}"
        );
        let bodies = w.log().starting("UID FETCH");
        let read = bodies.iter().filter(|l| l.contains("BODY.PEEK[])")).count();
        assert_eq!(read, 1, "{folder}: the own copy alone is read: {bodies:?}");
        assert!(changes(&w.log()).is_empty(), "{folder}");
    }
}
