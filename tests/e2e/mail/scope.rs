//! The declared mail scope: the filtered scope from a start date selects
//! whole threads by who the owner has written to and whether the mail is
//! list or bulk mail, and a thread once selected stays selected
//! (§FS-record.7, §FS-record.7.2); an excluded sender selects no thread, but
//! stays in a thread another message selects (§FS-record.7.1).

use akoe_testkit::ephor::source_block;
use akoe_testkit::{ImapConfig, Mail};

use super::world::{ALL_DELIVERED, OWNER, World, find, ids, words};

/// The filtered scope the activation of 2026-12-05 offers.
const FILTERED: &str = r#"start_date = 2026-11-05
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "filtered"
"#;

/// `mail-me` split by label, each scope filtered from the start date: `all`
/// holds the threads in no label room, `sourcing` the room `suppliers`
/// (§FS-names.6, §FS-record.7).
const SPLIT_FILTERED: &str = r#"name = "all"
start_date = 2026-11-05
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "filtered"
labels = "none"

[[scope]]
provider = "mail-me-sourcing"
name = "sourcing"
start_date = 2026-11-05
folders = ["INBOX"]
sent = "Sent"
archive = "Archive/Sourcing"
selection = "filtered"
labels = ["suppliers"]
"#;

const ANA: &str = "ana@example.com";
const BO: &str = "bo@example.com";
const CY: &str = "cy@example.com";
const LIST: &str = "growers@lists.example.com";

/// A mail from `from` to the owner.
fn inbound(id: &str, from: &str, subject: &str, text: &str) -> Mail {
    Mail::new()
        .id(id)
        .from(from)
        .to(OWNER)
        .subject(subject)
        .text(text)
}

/// A mail the growers' list delivers from `from`.
fn list_mail(id: &str, from: &str, text: &str) -> Mail {
    Mail::new()
        .id(id)
        .from(from)
        .to(LIST)
        .subject("[growers] Frost")
        .header("List-Id", "<growers.lists.example.com>")
        .header("List-Post", &format!("<mailto:{LIST}>"))
        .text(text)
}

/// A mail the owner sent, as its Sent copy keeps it.
fn sent(id: &str, to: &str, text: &str) -> Mail {
    Mail::new()
        .id(id)
        .from(OWNER)
        .to(to)
        .subject("Hello")
        .text(text)
}

fn filtered() -> World {
    let mut w = World::with(ImapConfig::default(), FILTERED);
    w.d.start().unwrap();
    w
}

/// The titles reported, in order.
fn titles(answer: &[serde_json::Value]) -> Vec<String> {
    answer
        .iter()
        .map(|c| c["title"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_newsletter_is_left_out_and_an_october_thread_with_a_november_reply_comes_whole() {
    // §FS-record.7.2: the first example, once the person confirmed the filtered scope.
    let w = filtered();
    let news = inbound(
        "<n1@news.example.com>",
        "news@news.example.com",
        "News",
        "Sale!",
    )
    .header("List-Id", "<news.example.com>")
    .header("List-Unsubscribe", "<mailto:leave@news.example.com>");
    let bulk = inbound(
        "<n2@shop.example.com>",
        "shop@shop.example.com",
        "Bulk",
        "Deals",
    )
    .header("Precedence", "bulk");
    let bcc_only = Mail::new()
        .id("<i1@billing.example.com>")
        .from("billing@billing.example.com")
        .to("accounts@billing.example.com")
        .subject("Invoice")
        .text("Due Friday.");
    let october = inbound("<t1@example.com>", ANA, "Plans", "October plans?");
    let november =
        inbound("<t2@example.com>", ANA, "Re: Plans", "Still on?").in_reply_to("<t1@example.com>");
    let only_october = inbound("<c1@example.com>", CY, "Old", "Long ago.");
    w.deliver("INBOX", &news, "2026-11-20T09:00:00Z");
    w.deliver("INBOX", &bulk, "2026-11-21T09:00:00Z");
    w.deliver("INBOX", &bcc_only, "2026-11-22T09:00:00Z");
    w.deliver("INBOX", &october, "2026-10-20T09:00:00Z");
    w.deliver("INBOX", &november, "2026-11-10T09:00:00Z");
    w.deliver("INBOX", &only_october, "2026-10-15T09:00:00Z");
    let answer = w.refresh();
    assert_eq!(titles(&answer), ["Plans"], "{answer:#?}");
    assert_eq!(words(&answer[0]), ["October plans?", "Still on?"]);
    let log = w.peers.imap.log();
    assert!(
        log.count("UID SEARCH SINCE 5-Nov-2026") > 0,
        "{:?}",
        log.lines()
    );
}

#[test]
fn list_mail_is_kept_from_people_and_lists_the_owner_has_written_to() {
    // §FS-record.7.2: To, Cc or Bcc, before the start date too; a list by its List-Post.
    let w = filtered();
    let before = sent("<s1@example.org>", BO, "Seeds?")
        .cc(CY)
        .bcc(ANA)
        .date("Tue, 01 Sep 2026 09:00:00 +0000");
    w.deliver("Sent", &before, "2026-09-01T09:00:00Z");
    for (n, from) in [(1, BO), (2, CY), (3, ANA), (4, "dee@lists.example.com")] {
        let m = list_mail(
            &format!("<l{n}@lists.example.com>"),
            from,
            &format!("Frost {n}"),
        );
        w.deliver("INBOX", &m, &format!("2026-11-2{n}T09:00:00Z"));
    }
    let answer = w.refresh();
    let all: Vec<String> = answer.iter().flat_map(words).collect();
    assert_eq!(
        all,
        ["Frost 1", "Frost 2", "Frost 3"],
        "a stranger's is out"
    );
    // The owner writes to the list's List-Post address: its strangers come in.
    w.deliver(
        "Sent",
        &sent("<s2@example.org>", LIST, "Thanks all."),
        "2026-12-01T09:00:00Z",
    );
    let answer = w.refresh();
    let all: Vec<String> = answer.iter().flat_map(words).collect();
    assert!(all.contains(&"Frost 4".to_owned()), "{all:?}");
}

#[test]
fn a_selected_thread_stays_after_what_selected_it_is_gone() {
    // §FS-record.7.2: neither a deleted Sent copy nor its only message after the date deselects.
    let w = filtered();
    let to_bo = sent("<s1@example.org>", BO, "Seeds?");
    let sent_uid = w.deliver("Sent", &to_bo, "2026-09-01T09:00:00Z");
    let bo = list_mail("<l1@lists.example.com>", BO, "Frost tonight.");
    w.deliver("INBOX", &bo, "2026-11-20T09:00:00Z");
    let october = inbound("<t1@example.com>", ANA, "Plans", "October plans?");
    let november =
        inbound("<t2@example.com>", ANA, "Re: Plans", "Still on?").in_reply_to("<t1@example.com>");
    w.deliver("INBOX", &october, "2026-10-20T09:00:00Z");
    let late = w.deliver("INBOX", &november, "2026-11-10T09:00:00Z");
    let answer = w.refresh();
    assert_eq!(titles(&answer), ["Plans", "[growers] Frost"]);
    w.peers.imap.expunge("Sent", sent_uid);
    w.peers.imap.expunge("INBOX", late);
    let answer = w.refresh();
    assert_eq!(titles(&answer), ["Plans", "[growers] Frost"]);
    assert_eq!(words(&answer[0]), ["October plans?"]);
}

/// `mail-me` split by label, started, and the source block of `sourcing`.
fn split() -> (World, serde_json::Value) {
    let mut w = World::with(ImapConfig::default(), SPLIT_FILTERED);
    w.peers.imap.create("Archive/Sourcing", 10);
    w.d.start().unwrap();
    let sourcing = source_block("mail-me-sourcing", "akoe-forge", "mail-me", "sourcing", 60);
    (w, sourcing)
}

/// The `BODY.PEEK[]` fetches the IMAP log holds after its first `from` lines.
fn bodies_since(w: &World, from: usize) -> Vec<String> {
    let mut lines = w.peers.imap.log().lines();
    lines
        .split_off(from)
        .into_iter()
        .filter(|l| l.contains("BODY.PEEK[]"))
        .collect()
}

#[test]
fn on_an_account_split_by_label_another_scopes_read_never_deselects_a_thread() {
    // §FS-record.7.2: `all`'s thread stays selected when its only message after the date goes.
    let (w, sourcing) = split();
    let october = inbound("<t1@example.com>", ANA, "Plans", "October plans?");
    let november =
        inbound("<t2@example.com>", BO, "Re: Plans", "Still on?").in_reply_to("<t1@example.com>");
    w.deliver("INBOX", &october, "2026-10-02T09:00:00Z");
    let late = w.deliver("INBOX", &november, "2026-11-10T09:00:00Z");
    assert_eq!(titles(&w.refresh()), ["Plans"]);
    // `sourcing` holds no thread in no label room: it selects and reads none.
    let before = w.peers.imap.log().lines().len();
    assert!(w.messages_of(&sourcing).unwrap().is_empty());
    assert_eq!(bodies_since(&w, before), Vec::<String>::new());
    w.peers.imap.expunge("INBOX", late);
    let answer = w.refresh();
    assert_eq!(titles(&answer), ["Plans"], "{answer:#?}");
    assert_eq!(words(&answer[0]), ["October plans?"]);
}

#[test]
fn on_an_account_split_by_label_a_retired_thread_is_read_whole_by_no_scope() {
    // §FS-record.7.2, §FS-record.4.1: retired in `all`, no read fetches its words again.
    let (w, sourcing) = split();
    let plans = inbound("<t1@example.com>", ANA, "Plans", "Still on?");
    w.deliver("INBOX", &plans, "2026-11-10T09:00:00Z");
    let sunday = inbound("<u1@example.com>", BO, "Sunday", "Lunch?");
    let uid = w.deliver("INBOX", &sunday, "2026-11-11T09:00:00Z");
    assert_eq!(ids(&w.refresh()), ["k1", "k2"]);
    let (code, out, err) = w.akoe(&["retire", "mail-me:k1"]);
    assert_eq!(code, 0, "{out}{err}");
    let before = w.peers.imap.log().lines().len();
    assert!(w.messages_of(&sourcing).unwrap().is_empty());
    assert_eq!(ids(&w.refresh()), ["k2"]);
    // Only Sunday's words, read by `all`.
    let fetch = format!("UID FETCH {uid} (UID BODY.PEEK[])");
    assert_eq!(bodies_since(&w, before), [fetch]);
}

#[test]
fn the_start_date_is_unchanged_after_a_reload() {
    // §FS-record.7: a fixed date the person confirmed; it never moves.
    let w = filtered();
    let start = |w: &World| {
        let shown = w.akoe_json(&["config", "show"]);
        shown["accounts"][0]["scopes"][0]["start_date"].clone()
    };
    assert_eq!(start(&w), "2026-11-05");
    let (code, out, err) = w.akoe(&["reload"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(start(&w), "2026-11-05");
}

#[test]
fn an_excluded_sender_selects_no_thread_but_stays_in_one_selected_otherwise() {
    // §FS-record.7.1: the bot's mail alone is out; in Ana's thread it is reported whole.
    let scope = format!("{ALL_DELIVERED}excluded_senders = [\"bot@example.com\"]\n");
    let mut w = World::with(ImapConfig::default(), &scope);
    w.d.start().unwrap();
    let alone = inbound("<b1@example.com>", "bot@example.com", "Delivery", "Today.");
    let ana = inbound("<a1@example.com>", ANA, "Parcel", "Did it come?");
    let in_thread = inbound(
        "<b2@example.com>",
        "bot@example.com",
        "Re: Parcel",
        "Delivered.",
    )
    .in_reply_to("<a1@example.com>");
    w.deliver("INBOX", &alone, "2026-12-01T08:00:00Z");
    w.deliver("INBOX", &ana, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &in_thread, "2026-12-01T10:00:00Z");
    let answer = w.refresh();
    assert_eq!(ids(&answer), ["k1"]);
    assert_eq!(words(find(&answer, "k1")), ["Did it come?", "Delivered."]);
}
