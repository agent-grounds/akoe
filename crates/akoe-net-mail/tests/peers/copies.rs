//! Which copy speaks for a message the server holds more than once: the
//! owner's own message is reported from its copy in Sent, or else from a copy
//! whose `From` is one of the owner's identities, never from a copy a list
//! sent back under the same `Message-ID` with its `From` rewritten
//! (§AR-networks.4.1, §FS-record.6.1). A reply's header fetch and a stale
//! message's words read outside an observation pick the copy the same way
//! (§AR-networks.4).

use akoe_model::NativeId;
use akoe_model::scope::MailSelection;
use akoe_net::Sender;
use akoe_net_fake::MemoryCache;
use akoe_testkit::Mail;

use crate::common::{OWNER, World, changes, observe, observe_fresh, scope};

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

/// Akoe's own accepted post, its Sent filing not yet done: the list's copy is
/// all the server holds, and it never speaks for the post, which is left out
/// of the read so the answer goes on showing it from its frozen bytes; a
/// list's copy of a post Akoe did not send, or one a read already showed, is
/// read as before (§AR-networks.4.1).
#[tokio::test]
async fn a_lists_copy_of_akoes_unshown_post_is_left_out() {
    let w = World::new().await;
    w.imap.deliver("INBOX", list_copy(), "2026-11-12T08:00:04Z");
    let s = scope(None, MailSelection::AllDelivered);
    let mut cache = MemoryCache::default();
    let o = observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(o.conversations.len(), 1, "not Akoe's own: read");
    cache
        .own_unshown
        .insert("<o9@example.org>".parse().unwrap());
    let o = observe(&w, &s, &mut cache).await.unwrap();
    assert!(o.conversations.is_empty(), "{:?}", o.conversations);
    let bodies = w.log().starting("UID FETCH");
    let read = bodies.iter().filter(|l| l.contains("BODY.PEEK[])")).count();
    assert_eq!(read, 1, "the first read's alone: {bodies:?}");
    w.imap
        .deliver("Sent", post(OWNER).build(), "2026-11-12T08:00:01Z");
    let o = observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(o.conversations[0].messages[0].author.as_str(), OWNER);
}

#[tokio::test]
async fn the_header_and_words_fetch_read_the_copy_that_speaks_for_the_message() {
    // §AR-networks.4.1: the owner's copy in Sent, else one From the owner, before the list's.
    let id: NativeId = "<o9@example.org>".parse().unwrap();
    for (folder, from) in [
        ("Sent", "owner@example.org"),
        ("Archive", "Owner <owner@example.org>"),
    ] {
        let w = World::new().await;
        w.imap.deliver("INBOX", list_copy(), "2026-11-12T08:00:04Z");
        w.imap
            .deliver(folder, post(from).build(), "2026-11-12T08:00:01Z");
        let mut sender = w.adapter().sender;
        let h = sender.headers_of(&id).await.unwrap().expect("a copy");
        assert_eq!(h.subject.as_deref(), Some("Seed swap Saturday"), "{folder}");
        assert_eq!(h.from, ["owner@example.org"], "{folder}");
        assert_eq!(h.message_id.as_ref(), Some(&id), "{folder}");
        let words = sender.words_of(&id).await;
        assert_eq!(
            words.as_deref(),
            Some("Bring your spare seed potatoes."),
            "{folder}"
        );
        assert!(changes(&w.log()).is_empty(), "{folder}");
    }
}

#[tokio::test]
async fn the_header_fetch_reads_someone_elses_mail_from_its_first_copy_in_reading_order() {
    // §AR-networks.4.1: no copy is the owner's, so the first in reading order, INBOX before
    // the archive, speaks: Bo's own, not the list's copy filed in Archive.
    let w = World::new().await;
    let bo = |from: &str, subject: &str| {
        Mail::new()
            .id("<o12@example.com>")
            .from(from)
            .to("owner@example.org")
            .cc("growers@lists.example.org")
            .subject(subject)
            .date("Tue, 01 Dec 2026 09:00:00 +0000")
            .text("Ten crates.")
            .build()
    };
    let back = bo(
        "Bo via Growers <growers@lists.example.org>",
        "[Growers] Order 12",
    );
    w.imap.deliver("Archive", back, "2026-12-01T09:00:03Z");
    w.imap.deliver(
        "INBOX",
        bo("Bo <bo@example.com>", "Order 12"),
        "2026-12-01T09:00:01Z",
    );
    let h = w
        .adapter()
        .sender
        .headers_of(&"<o12@example.com>".parse().unwrap())
        .await
        .unwrap()
        .expect("a copy");
    assert_eq!(h.from, ["bo@example.com"]);
    assert_eq!(h.subject.as_deref(), Some("Order 12"));
}
