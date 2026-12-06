//! The mail reader against the scripted IMAP peer: what one `observe` finds,
//! and every command it sends (§AR-networks.4, §FS-record.1.2, §FS-names.2).

use akoe_model::message::Attachments;
use akoe_model::scope::MailSelection;
use akoe_net_fake::MemoryCache;
use akoe_testkit::Mail;
use akoe_testkit::imap::{Action, Fault};

use crate::common::{World, changes, observe_fresh, scope};

pub(crate) fn ana_october() -> Vec<u8> {
    Mail::new()
        .id("<a1@example.org>")
        .from("Ana <ana@example.org>")
        .to("owner@example.org")
        .subject("Seed potatoes")
        .date("Fri, 02 Oct 2026 09:00:00 +0000")
        .text("Do you still need seed potatoes?")
        .build()
}

pub(crate) fn owner_answer() -> Vec<u8> {
    Mail::new()
        .id("<o1@example.org>")
        .from("owner@example.org")
        .to("ana@example.org")
        .subject("Re: Seed potatoes")
        .date("Sat, 03 Oct 2026 10:00:00 +0000")
        .in_reply_to("<a1@example.org>")
        .references("<a1@example.org>")
        .text("Yes, 40 kg.")
        .build()
}

pub(crate) fn bo_reply() -> Vec<u8> {
    Mail::new()
        .id("<b1@example.org>")
        .from("Bo <bo@example.org>")
        .to("owner@example.org")
        .subject("Re: Seed potatoes")
        .date("Tue, 10 Nov 2026 09:14:00 +0000")
        .in_reply_to("<a1@example.org>")
        .references("<a1@example.org>")
        .text("Ana asked me to confirm: 40 kg on Friday.")
        .build()
}

/// §AR-networks.4's second example: a reply after the start date brings the
/// thread whole, Ana's October message by `References` and the owner's answer
/// from Sent by `In-Reply-To` (§FS-names.2, §FS-record.7.2).
#[tokio::test]
async fn a_reply_after_the_start_date_brings_its_whole_thread() {
    let w = World::new().await;
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    w.imap
        .deliver("Sent", owner_answer(), "2026-10-03T10:00:00Z");
    w.imap.deliver("INBOX", bo_reply(), "2026-11-10T09:14:03Z");
    let o = observe_fresh(&w, &scope(Some("2026-11-05"), MailSelection::Filtered))
        .await
        .unwrap();
    assert_eq!(o.conversations.len(), 1);
    let c = &o.conversations[0];
    assert!(c.selected);
    let ids: Vec<&str> = c.messages.iter().map(|m| m.native_id.as_str()).collect();
    assert_eq!(
        ids,
        ["<a1@example.org>", "<o1@example.org>", "<b1@example.org>"]
    );
    assert_eq!(c.messages[0].author.as_str(), "ana@example.org");
    assert_eq!(c.messages[0].author_name.as_deref(), Some("Ana"));
    assert_eq!(
        c.messages[1].words.as_deref().map(str::trim),
        Some("Yes, 40 kg.")
    );
    assert_eq!(c.messages[2].sent_at.to_string(), "2026-11-10T09:14:00Z");
    assert_eq!(
        c.messages[2].received_at.unwrap().to_string(),
        "2026-11-10T09:14:03Z"
    );
    assert_eq!(c.venue.name.as_deref(), Some("Seed potatoes"));
    let log = w.log();
    assert_eq!(log.starting("UID SEARCH SINCE 5-Nov-2026").len(), 3);
    assert_eq!(
        log.count("UID SEARCH ALL"),
        1,
        "Sent is listed from its first UID"
    );
    assert!(
        log.count("UID SEARCH OR HEADER Message-ID") >= 1,
        "{:?}",
        log.lines()
    );
    assert!(changes(&log).is_empty(), "{:?}", changes(&log));
}

/// §AR-networks.4's first example: mail read on the phone while Akoe was down
/// is found by the listing, fetched with `BODY.PEEK`, and stays as it was
/// (§FS-record.1.2).
#[tokio::test]
async fn mail_read_elsewhere_is_found_and_left_as_it_was() {
    let w = World::new().await;
    let raw = Mail::new()
        .id("<s1@supplier.example.org>")
        .from("orders@supplier.example.org")
        .to("owner@example.org")
        .subject("Order 12")
        .text("Your order ships on Monday.")
        .build();
    w.imap
        .deliver_with_flags("INBOX", raw, "2026-11-12T08:00:00Z", &["\\Seen"]);
    let unread = w.imap.deliver("INBOX", bo_reply(), "2026-11-12T09:00:00Z");
    let o = observe_fresh(&w, &scope(Some("2026-11-05"), MailSelection::Filtered))
        .await
        .unwrap();
    assert_eq!(o.conversations.len(), 2);
    let inbox = w.imap.folder("INBOX").unwrap();
    assert!(inbox.get(1).unwrap().flags.contains("\\Seen"));
    assert!(
        inbox.get(unread).unwrap().flags.is_empty(),
        "nothing is marked read"
    );
    assert!(w.log().count("UID SEARCH UNSEEN") == 0);
    assert!(changes(&w.log()).is_empty());
}

/// Any step that does not finish fails the whole read, naming the folder;
/// nothing partial is an observation (§FS-record.1.2).
#[tokio::test]
async fn a_dropped_body_fetch_fails_the_whole_read() {
    let w = World::new().await;
    w.imap.deliver("INBOX", bo_reply(), "2026-11-10T09:14:03Z");
    w.imap
        .fault(Fault::new("UID FETCH 1 (UID BODY.PEEK[])", Action::Drop));
    let e = observe_fresh(&w, &scope(Some("2026-11-05"), MailSelection::Filtered))
        .await
        .unwrap_err();
    assert_eq!(e.to_string(), "read of INBOX did not finish");
}

/// Another session's flag change, which the server reports as an untagged
/// `FETCH` inside the reader's own `UID FETCH`, is no unfinished read, and a
/// message whose body arrives after it is no message gone: the step finished
/// and returned it (§AR-networks.4).
#[tokio::test]
async fn another_sessions_flag_change_during_a_fetch_is_no_failed_read() {
    for on in [
        "UID FETCH 1 (UID FLAGS INTERNALDATE",
        "UID FETCH 1 (UID BODY.PEEK[])",
    ] {
        let w = World::new().await;
        w.imap.deliver("INBOX", bo_reply(), "2026-11-10T09:14:03Z");
        let seen = "* 1 FETCH (UID 1 FLAGS (\\Seen))".to_owned();
        w.imap.fault(Fault::new(on, Action::Unsolicited(seen)));
        let o = observe_fresh(&w, &scope(Some("2026-11-05"), MailSelection::Filtered))
            .await
            .unwrap_or_else(|e| panic!("{on}: {e}"));
        assert_eq!(o.conversations.len(), 1, "{on}");
        let words = o.conversations[0].messages[0].words.as_deref();
        assert!(
            words.unwrap_or_default().contains("40 kg on Friday"),
            "{on}"
        );
    }
}

/// A message with two listed copies whose chosen copy is expunged before its
/// body is fetched is read from the other copy: the empty `BODY.PEEK` says
/// that copy is gone from its folder, not the message from the account, and
/// the thread is still reported whole (§AR-networks.4, §FS-record.1.2).
#[tokio::test]
async fn a_message_whose_chosen_copy_vanishes_is_read_from_another_copy() {
    // Bo's reply twice in INBOX, or once in INBOX and once in Archive.
    for twin in ["INBOX", "Archive"] {
        let w = World::new().await;
        w.imap
            .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
        let first = w.imap.deliver("INBOX", bo_reply(), "2026-11-10T09:14:03Z");
        w.imap.deliver(twin, bo_reply(), "2026-11-10T09:14:04Z");
        let gone = Action::Expunge {
            folder: "INBOX".into(),
            uid: first,
        };
        w.imap
            .fault(Fault::new("UID FETCH 1:2 (UID BODY.PEEK[])", gone));
        let o = observe_fresh(&w, &scope(Some("2026-11-05"), MailSelection::Filtered))
            .await
            .unwrap_or_else(|e| panic!("{twin}: {e}"));
        assert_eq!(o.conversations.len(), 1, "{twin}");
        let ids: Vec<&str> = o.conversations[0]
            .messages
            .iter()
            .map(|m| m.native_id.as_str())
            .collect();
        assert_eq!(ids, ["<a1@example.org>", "<b1@example.org>"], "{twin}");
        let bodies = w.log().starting("UID FETCH");
        let retried = bodies.iter().filter(|l| l.contains("BODY.PEEK[])")).count();
        assert_eq!(retried, 2, "{twin}: {bodies:?}");
        assert!(changes(&w.log()).is_empty(), "{twin}");
    }
}

/// A server that stops answering fails the read within the timeout.
#[tokio::test]
async fn a_hung_search_fails_the_read_within_its_timeout() {
    let w = World::new().await;
    w.imap.fault(Fault::new("UID SEARCH", Action::Hang).nth(2));
    let mut settings = w.settings();
    settings.timeout = std::time::Duration::from_millis(300);
    let mut reader = akoe_net_mail::MailAdapter::new(settings).reader;
    let s = scope(Some("2026-11-05"), MailSelection::Filtered);
    let e = akoe_net::Reader::observe(&mut reader, &s, &mut MemoryCache::default())
        .await
        .unwrap_err();
    assert_eq!(e.to_string(), "read of Archive did not finish");
}

/// The filtered scope leaves out a newsletter and takes mail from someone
/// the owner wrote to; all delivered mail takes both (§FS-record.7.2).
#[tokio::test]
async fn the_filtered_scope_leaves_out_bulk_mail_the_owner_never_answered() {
    let w = World::new().await;
    let news = Mail::new()
        .id("<n1@news.example.com>")
        .from("news@news.example.com")
        .to("owner@example.org")
        .header("List-Id", "<weekly.news.example.com>")
        .subject("Weekly")
        .text("This week.")
        .build();
    let cy = Mail::new()
        .id("<c1@example.com>")
        .from("cy@example.com")
        .to("team@example.com")
        .subject("Prices")
        .text("New prices attached.")
        .build();
    let to_cy = Mail::new()
        .id("<o2@example.org>")
        .from("owner@example.org")
        .to("cy@example.com")
        .subject("Hello")
        .text("Hello Cy.")
        .build();
    w.imap.deliver("INBOX", news, "2026-11-11T08:00:00Z");
    w.imap.deliver("INBOX", cy, "2026-11-11T09:00:00Z");
    w.imap.deliver("Sent", to_cy, "2026-09-01T09:00:00Z");
    let filtered = observe_fresh(&w, &scope(Some("2026-11-05"), MailSelection::Filtered))
        .await
        .unwrap();
    let ids: Vec<&str> = filtered
        .conversations
        .iter()
        .map(|c| c.messages[0].native_id.as_str())
        .collect();
    assert_eq!(ids, ["<c1@example.com>"]);
    let all = observe_fresh(&w, &scope(None, MailSelection::AllDelivered))
        .await
        .unwrap();
    assert_eq!(all.conversations.len(), 3);
}

/// Files and HTML are read as every read reports them, and a message with no
/// `Message-ID` gets a digest that moving it keeps (§FS-interfaces.3.4).
#[tokio::test]
async fn attachments_html_and_a_missing_message_id() {
    let w = World::new().await;
    let invoice = Mail::new()
        .id("<i1@supplier.example.org>")
        .from("orders@supplier.example.org")
        .to("owner@example.org")
        .subject("Invoice")
        .html("<p>Invoice <b>attached</b>.</p><img src=\"cid:logo@supplier.example.org\">")
        .inline_image("logo@supplier.example.org", "image/png", b"png")
        .attach("invoice.pdf", "application/pdf", b"%PDF-1.4")
        .build();
    let bare = Mail::new()
        .from("ana@example.org")
        .to("owner@example.org")
        .subject("No id")
        .text("This message has no Message-ID.")
        .build();
    w.imap.deliver("INBOX", invoice, "2026-11-11T08:00:00Z");
    w.imap
        .deliver("INBOX", bare.clone(), "2026-11-11T09:00:00Z");
    w.imap.deliver("Archive", bare, "2026-11-11T09:00:00Z");
    let o = observe_fresh(&w, &scope(Some("2026-11-05"), MailSelection::Filtered))
        .await
        .unwrap();
    assert_eq!(o.conversations.len(), 2);
    let m = &o.conversations[0].messages[0];
    assert!(m.words.as_deref().unwrap().contains("Invoice attached."));
    let Attachments::Known(files) = &m.attachments else {
        panic!("files are known after a body fetch");
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "invoice.pdf");
    let bare = &o.conversations[1];
    assert_eq!(
        bare.messages.len(),
        1,
        "two copies of one message are one message"
    );
    assert!(
        bare.messages[0]
            .native_id
            .as_str()
            .starts_with("akoe-digest:")
    );
}

/// A `From` whose address has a quoted local part holding a space is an
/// address, so it is its message's author, each space written `%20` since an
/// author holds no whitespace; the display name is the one of the `From`
/// entry the author came from, the first holding an address, so a quoted
/// local part is no name and a bare name before a comma is not taken for one
/// (§FS-names.4.4, §FS-names.4.4.1, §AR-networks.4.1).
#[tokio::test]
async fn a_quoted_local_part_with_a_space_is_its_author_and_no_name() {
    let w = World::new().await;
    for (n, from) in [
        "\"Bo Smith\"@supplier.example.org",
        "Smith, John <john@supplier.example.org>",
        "Dee <\"dee smith\"@supplier.example.org>",
    ]
    .into_iter()
    .enumerate()
    {
        let m = Mail::new()
            .id(&format!("<q{n}@supplier.example.org>"))
            .from(from)
            .to("owner@example.org")
            .subject(&format!("Order {n}"))
            .text("Ten crates.");
        w.imap.deliver("INBOX", m.build(), "2026-11-11T08:00:00Z");
    }
    let o = observe_fresh(&w, &scope(None, MailSelection::AllDelivered))
        .await
        .unwrap();
    let mut authors: Vec<(String, Option<String>)> = o
        .conversations
        .iter()
        .map(|c| {
            let m = &c.messages[0];
            (m.author.to_string(), m.author_name.clone())
        })
        .collect();
    authors.sort();
    let name = |n: &str| Some(n.to_owned());
    assert_eq!(
        authors,
        [
            ("\"bo%20smith\"@supplier.example.org".to_owned(), None),
            (
                "\"dee%20smith\"@supplier.example.org".to_owned(),
                name("Dee")
            ),
            ("john@supplier.example.org".to_owned(), name("John")),
        ]
    );
}
