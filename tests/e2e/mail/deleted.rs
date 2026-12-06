//! A mail deleted from the server leaves the answer unmarked (§FS-record.6.3),
//! and a reply then answers the newest message the answer still shows, as a
//! mail client's Reply All does (§FS-sending.11, §FS-sending.11.1): a deleted
//! message is never the one a reply answers, before the cache is deleted or
//! after, and on an account split by label whichever source read since.

use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{ImapConfig, Mail};
use serde_json::{Value, json};

use super::split::split_sent;
use super::world::{ALL_DELIVERED, OWNER, SUPPLIER, World, descriptor, find, to_owner, words};

/// The filtered scope the activation of 2026-12-05 offers.
const FILTERED: &str = r#"start_date = 2026-11-05
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "filtered"
"#;

const ANA: &str = "ana@example.com";

/// `mail-me` reading `scope`, started.
fn started(scope: &str) -> World {
    let mut w = World::with(ImapConfig::default(), scope);
    w.d.start().unwrap();
    w
}

/// Ana's October question and her November reply to it, delivered; the
/// reply's UID.
fn ana_writes_twice(w: &World) -> u32 {
    let october = Mail::new()
        .id("<t1@example.com>")
        .from(ANA)
        .to(OWNER)
        .subject("Plans")
        .text("October plans?");
    let november = Mail::new()
        .id("<t2@example.com>")
        .from(ANA)
        .to(OWNER)
        .subject("Re: Plans")
        .in_reply_to("<t1@example.com>")
        .references("<t1@example.com>")
        .text("Still on?");
    w.deliver("INBOX", &october, "2026-10-20T09:00:00Z");
    w.deliver("INBOX", &november, "2026-11-10T09:00:00Z")
}

/// `akoe-forge reply` of `text` on `conversation`'s descriptor, which must be
/// accepted; the mail submitted.
fn accepted_reply(w: &World, conversation: &Value, text: &str) -> String {
    let (code, answer) = w.reply(&descriptor(conversation), text);
    assert_eq!(
        (code, &answer["status"]),
        (0, &Value::from("accepted")),
        "{answer}"
    );
    let sent = w.peers.smtp.submissions();
    String::from_utf8_lossy(&sent.last().unwrap().data).into_owned()
}

/// How many folders a reply's header fetch searched for `id`: the read
/// itself searches with `OR`, never for a `Message-ID` alone.
fn header_searches(w: &World, id: &str) -> usize {
    w.peers
        .imap
        .log()
        .count(&format!("UID SEARCH HEADER Message-ID \"{id}\""))
}

fn has_lines(data: &str, lines: &[&str]) {
    for line in lines {
        assert!(data.contains(line), "no {line:?} in {data}");
    }
}

#[test]
fn a_reply_after_the_newest_message_is_deleted_answers_the_one_still_shown() {
    // §FS-record.6.3: Ana's deleted "Still on?" leaves the answer; §FS-sending.11: the
    // reply answers "October plans?", the newest message the answer still shows.
    let w = started(FILTERED);
    let late = ana_writes_twice(&w);
    assert_eq!(
        words(find(&w.refresh(), "k1")),
        ["October plans?", "Still on?"]
    );
    w.peers.imap.expunge("INBOX", late);
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    assert_eq!(words(k1), ["October plans?"]);
    let data = accepted_reply(&w, k1, "Yes, Saturday.");
    has_lines(
        &data,
        &[
            "In-Reply-To: <t1@example.com>",
            "To: ana@example.com",
            "Subject: Re: Plans",
        ],
    );
    assert_eq!(header_searches(&w, "<t2@example.com>"), 0, "the read knew");
}

#[test]
fn a_reply_after_the_owners_newest_reply_is_deleted_from_sent_answers_the_supplier() {
    // §FS-record.6.3, §FS-sending.11.1: the owner answers from the phone, then deletes
    // that Sent copy; the next reply goes to the supplier, whose mail is newest again.
    let w = started(ALL_DELIVERED);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    let phone = Mail::new()
        .id("<p1@example.org>")
        .from(OWNER)
        .to(SUPPLIER)
        .subject("Re: Crates")
        .in_reply_to("<a1@supplier.example.org>")
        .references("<a1@supplier.example.org>")
        .text("Ten.");
    let copy = w.deliver("Sent", &phone, "2026-12-01T10:00:00Z");
    assert_eq!(words(find(&w.refresh(), "k1")), ["How many?", "Ten."]);
    w.peers.imap.expunge("Sent", copy);
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    assert_eq!(words(k1), ["How many?"]);
    let data = accepted_reply(&w, k1, "Twelve.");
    has_lines(
        &data,
        &[
            "In-Reply-To: <a1@supplier.example.org>",
            "To: orders@supplier.example.org",
        ],
    );
    assert_eq!(header_searches(&w, "<p1@example.org>"), 0, "the read knew");
}

/// Ana's "Still on?" deleted and read gone, then the cache deleted while
/// akoed is stopped, as no command does; the answer before.
fn deleted_then_cache_deleted() -> (World, Value) {
    let mut w = started(FILTERED);
    let late = ana_writes_twice(&w);
    w.refresh();
    w.peers.imap.expunge("INBOX", late);
    let answer = w.refresh();
    let k1 = find(&answer, "k1").clone();
    assert_eq!(words(&k1), ["October plans?"]);
    w.d.stop().unwrap();
    {
        let mut store = akoe_store::Store::open(&w.d.store_path("mail-me")).unwrap();
        let tx = store.begin().unwrap();
        tx.clear_cache(akoe_model::Network::Mail).unwrap();
        tx.commit().unwrap();
    }
    w.d.start().unwrap();
    (w, k1)
}

#[test]
fn a_reply_after_the_cache_is_deleted_still_passes_over_the_deleted_message() {
    // §FS-record.2.2: "Deleting the cache changes no answer"; §FS-sending.11.1: with no
    // index, the deleted "Still on?" is looked for, found in no folder, and passed over.
    let (w, k1) = deleted_then_cache_deleted();
    let data = accepted_reply(&w, &k1, "Yes, Saturday.");
    has_lines(
        &data,
        &["In-Reply-To: <t1@example.com>", "To: ana@example.com"],
    );
    // Sent, INBOX and Archive each searched, none holding it.
    assert_eq!(header_searches(&w, "<t2@example.com>"), 3);
}

#[test]
fn a_header_search_that_does_not_finish_finds_nothing_gone() {
    // §FS-sending.11.1: "A mail reply whose newest message's headers Akoe cannot read is
    // refused"; INBOX's search fails after Sent's, so nothing is sent until one finishes.
    let (w, k1) = deleted_then_cache_deleted();
    w.peers.imap.fault(
        Fault::new(
            "UID SEARCH HEADER Message-ID",
            Action::No("[UNAVAILABLE] try later".into()),
        )
        .nth(2),
    );
    assert_eq!(
        w.reply(&descriptor(&k1), "Yes, Saturday."),
        (
            0,
            json!({"status": "refused", "note":
                "mail-me: cannot read the newest message's headers; nothing sent"})
        )
    );
    assert!(w.peers.smtp.submissions().is_empty());
    let data = accepted_reply(&w, &k1, "Yes, Saturday.");
    assert!(data.contains("In-Reply-To: <t1@example.com>"), "{data}");
}

/// [`split_sent`] with `Sent/Sourcing`, and a third source, `sales`, that
/// declares a `sent` of its own too, so no scope reads every folder.
fn split_three_sent() -> String {
    split_sent(Some("Sent/Sourcing"))
        + "\n[[scope]]\nprovider = \"mail-me-sales\"\nname = \"sales\"\nfolders = [\"INBOX\"]\n\
           sent = \"Sent/Sales\"\narchive = \"Archive/Sales\"\nselection = \"all-delivered\"\n\
           labels = [\"sales\"]\n"
}

#[test]
fn a_reply_after_a_newest_mail_no_search_finds_is_deleted_answers_the_one_before() {
    // §FS-sending.11.1: "a reply in a thread whose newest message was deleted answers the
    // message before it", also where the label sources declare `sent` folders the direct
    // source never reads, and the deleted mail has an 8-bit `Message-ID` or none.
    let october = Mail::new()
        .id("<t1@example.com>")
        .from(ANA)
        .to(OWNER)
        .subject("Plans")
        .text("October plans?");
    let still = Mail::new()
        .from(ANA)
        .to(OWNER)
        .subject("Re: Plans")
        .in_reply_to("<t1@example.com>")
        .references("<t1@example.com>")
        .text("Still on?");
    for scopes in [split_sent(Some("Sent/Sourcing")), split_three_sent()] {
        for newest in [
            still.clone().id("<2@m\u{fc}nchen.example.org>"),
            still.clone(),
        ] {
            let mut w = World::with(ImapConfig::default(), &scopes);
            for (folder, validity) in [
                ("Archive/Sourcing", 10),
                ("Sent/Sourcing", 12),
                ("Archive/Sales", 13),
                ("Sent/Sales", 14),
            ] {
                w.peers.imap.create(folder, validity);
            }
            w.d.start().unwrap();
            w.deliver("INBOX", &october, "2026-10-20T09:00:00Z");
            let late = w.deliver("INBOX", &newest, "2026-11-10T09:00:00Z");
            let shown = ["October plans?", "Still on?"];
            assert_eq!(words(find(&w.refresh(), "k1")), shown);
            // The owner deletes "Still on?" on the phone; the direct source reads next.
            w.peers.imap.expunge("INBOX", late);
            let answer = w.refresh();
            let k1 = find(&answer, "k1");
            assert_eq!(words(k1), ["October plans?"]);
            let data = accepted_reply(&w, k1, "Yes, Saturday.");
            has_lines(
                &data,
                &["In-Reply-To: <t1@example.com>", "To: ana@example.com"],
            );
        }
    }
}

#[test]
fn a_reply_after_a_read_that_could_not_list_every_folder_answers_the_one_before_once_one_does() {
    // §FS-sending.11.1: "a reply in a thread whose newest message was deleted answers the
    // message before it"; the refresh that read the deletion could not list `Sent/Sourcing`,
    // so the reply is refused until the next refresh, which drops nothing, has listed it.
    let october = Mail::new()
        .id("<t1@example.com>")
        .from(ANA)
        .to(OWNER)
        .subject("Plans")
        .text("October plans?");
    let still = Mail::new()
        .id("<2@m\u{fc}nchen.example.org>")
        .from(ANA)
        .to(OWNER)
        .subject("Re: Plans")
        .in_reply_to("<t1@example.com>")
        .references("<t1@example.com>")
        .text("Still on?");
    let mut w = World::with(ImapConfig::default(), &split_sent(Some("Sent/Sourcing")));
    for (folder, validity) in [("Archive/Sourcing", 10), ("Sent/Sourcing", 12)] {
        w.peers.imap.create(folder, validity);
    }
    w.d.start().unwrap();
    w.deliver("INBOX", &october, "2026-10-20T09:00:00Z");
    let late = w.deliver("INBOX", &still, "2026-11-10T09:00:00Z");
    assert_eq!(
        words(find(&w.refresh(), "k1")),
        ["October plans?", "Still on?"]
    );
    w.peers.imap.expunge("INBOX", late);
    let refused = Action::No("[UNAVAILABLE] try later".into());
    w.peers
        .imap
        .fault(Fault::new("EXAMINE \"Sent/Sourcing\"", refused));
    let answer = w.refresh();
    let k1 = find(&answer, "k1");
    assert_eq!(words(k1), ["October plans?"]);
    let unread = "mail-me: cannot read the newest message's headers; nothing sent";
    assert_eq!(
        w.reply(&descriptor(k1), "Yes, Saturday."),
        (0, json!({"status": "refused", "note": unread}))
    );
    assert!(w.peers.smtp.submissions().is_empty());
    let answer = w.refresh();
    let listed = w.peers.imap.log().count("EXAMINE \"Sent/Sourcing\"");
    assert_eq!(listed, 2, "listed again by the refresh that marks");
    let k1 = find(&answer, "k1");
    assert_eq!(words(k1), ["October plans?"]);
    let data = accepted_reply(&w, k1, "Yes, Saturday.");
    has_lines(
        &data,
        &["In-Reply-To: <t1@example.com>", "To: ana@example.com"],
    );
}

#[test]
fn a_reply_after_the_cache_is_deleted_answers_the_one_before_a_deleted_mail_no_search_finds() {
    // §FS-sending.11.1: "So too after the cache is deleted ...: such a reply is refused,
    // nothing sent, until a refresh has finished, and from then on answers the message
    // before", for a "Still on?" whose `Message-ID` is 8-bit or missing.
    let october = Mail::new()
        .id("<t1@example.com>")
        .from(ANA)
        .to(OWNER)
        .subject("Plans")
        .text("October plans?");
    let still = Mail::new()
        .from(ANA)
        .to(OWNER)
        .subject("Re: Plans")
        .in_reply_to("<t1@example.com>")
        .references("<t1@example.com>")
        .text("Still on?");
    for newest in [still.clone().id("<2@m\u{fc}nchen.example.org>"), still] {
        let mut w = started(FILTERED);
        w.deliver("INBOX", &october, "2026-10-20T09:00:00Z");
        let late = w.deliver("INBOX", &newest, "2026-11-10T09:00:00Z");
        let shown = ["October plans?", "Still on?"];
        assert_eq!(words(find(&w.refresh(), "k1")), shown);
        w.peers.imap.expunge("INBOX", late);
        let answer = w.refresh();
        let k1 = descriptor(find(&answer, "k1"));
        assert_eq!(words(find(&answer, "k1")), ["October plans?"]);
        w.d.stop().unwrap();
        {
            let mut store = akoe_store::Store::open(&w.d.store_path("mail-me")).unwrap();
            let tx = store.begin().unwrap();
            tx.clear_cache(akoe_model::Network::Mail).unwrap();
            tx.commit().unwrap();
        }
        w.d.start().unwrap();
        // Nothing says the mail left: no read has listed the folders since.
        let unread = "mail-me: cannot read the newest message's headers; nothing sent";
        assert_eq!(
            w.reply(&k1, "Yes, Saturday."),
            (0, json!({"status": "refused", "note": unread}))
        );
        assert!(w.peers.smtp.submissions().is_empty());
        let answer = w.refresh();
        let k1 = find(&answer, "k1");
        assert_eq!(words(k1), ["October plans?"]);
        let data = accepted_reply(&w, k1, "Yes, Saturday.");
        has_lines(
            &data,
            &["In-Reply-To: <t1@example.com>", "To: ana@example.com"],
        );
    }
}
