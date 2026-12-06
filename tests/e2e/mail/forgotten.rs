//! A deleted mail no search finds, a digest or an 8-bit id, once the cache
//! that remembered its deletion is deleted too: a reply is refused until a
//! refresh has listed every folder, and then answers the message before, where
//! the refresh can judge the mail gone; one sent or received before the day
//! after the start date, or with no `Date`, it cannot, and the reply stays
//! refused while that mail is the newest (§FS-sending.11.1, §FS-record.2.2).

use akoe_testkit::Mail;
use serde_json::{Value, json};

use super::deleted::{ANA, FILTERED, accepted_reply, has_lines, started};
use super::world::{OWNER, World, descriptor, find, words};

/// A `Message-ID` past 7-bit, which no search finds.
const EIGHT_BIT: &str = "<2@m\u{fc}nchen.example.org>";

/// Ana's "Still on?" of 2026-11-10 in reply to her October question, with no
/// `Message-ID`; `dated` gives it a `Date`.
fn still_on(dated: Option<&str>) -> Mail {
    let still = Mail::new()
        .from(ANA)
        .to(OWNER)
        .subject("Re: Plans")
        .in_reply_to("<t1@example.com>")
        .references("<t1@example.com>")
        .text("Still on?");
    match dated {
        Some(d) => still.date(d),
        None => still,
    }
}

/// Ana's October question, then `newest`, received on 2026-11-10 under an id
/// no search finds, read, deleted on the phone and read gone, and the cache
/// then deleted while akoed is stopped: a reply is refused, nothing sent,
/// since nothing says the mail left.
fn unsearchable_then_cache_deleted(newest: &Mail) -> World {
    let october = Mail::new()
        .id("<t1@example.com>")
        .from(ANA)
        .to(OWNER)
        .subject("Plans")
        .text("October plans?");
    let mut w = started(FILTERED);
    w.deliver("INBOX", &october, "2026-10-20T09:00:00Z");
    let late = w.deliver("INBOX", newest, "2026-11-10T09:00:00Z");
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
    assert_eq!(w.reply(&k1, "Yes, Saturday."), unread_refusal());
    assert!(w.peers.smtp.submissions().is_empty());
    w
}

/// The refusal of a reply whose newest message's headers no search can read.
fn unread_refusal() -> (i32, Value) {
    let unread = "mail-me: cannot read the newest message's headers; nothing sent";
    (0, json!({"status": "refused", "note": unread}))
}

#[test]
fn a_reply_after_the_cache_is_deleted_answers_the_one_before_a_deleted_mail_no_search_finds() {
    // §FS-sending.11.1: "So too after the cache is deleted ...: such a reply is refused,
    // nothing sent, until a refresh has finished, and from then on answers the message
    // before", for a "Still on?" whose `Message-ID` is 8-bit or missing.
    let still = still_on(Some("Tue, 10 Nov 2026 08:59:00 +0000"));
    for newest in [still.clone().id(EIGHT_BIT), still] {
        let w = unsearchable_then_cache_deleted(&newest);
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

#[test]
fn a_reply_stays_refused_while_its_newest_is_a_deleted_mail_no_refresh_can_judge() {
    // §FS-sending.11.1: a deleted mail sent before the day after the source's start date, or
    // with no `Date`, "is the exception": once the cache is deleted, "a reply whose newest
    // message it is stays refused while it is the newest".
    let early = still_on(Some("Wed, 04 Nov 2026 18:00:00 +0000"));
    for newest in [
        early.id(EIGHT_BIT),
        still_on(None).id(EIGHT_BIT),
        still_on(None),
    ] {
        let w = unsearchable_then_cache_deleted(&newest);
        let answer = w.refresh();
        let k1 = find(&answer, "k1");
        assert_eq!(words(k1), ["October plans?"]);
        assert_eq!(w.reply(&descriptor(k1), "Yes, Saturday."), unread_refusal());
        assert!(w.peers.smtp.submissions().is_empty());
    }
}
