//! A mail account split by label room holds each thread once: a thread in no
//! label room is answered by the source reading `labels = "none"` alone, one
//! labelled from its first message by its label's source alone, and a direct
//! thread's first label moves it to the label's source under the same id
//! (§FS-names.6, §FS-names.6.1, §FS-names.3.3).

use akoe_testkit::ephor::source_block;
use akoe_testkit::{ImapConfig, Mail};
use serde_json::json;

use super::settle::SPLIT;
use super::world::{
    OWNER, SUPPLIER, World, descriptor, find, from_now, ids, messages_of, to_owner, words,
};

const SUPPLIERS: &str = "mail:owner@example.org/label/suppliers";

#[test]
fn a_split_account_holds_each_thread_once_and_a_first_label_moves_it() {
    // §FS-names.6.1: "a split account holds each conversation once"; §FS-names.6: the
    // owner labels a direct thread `suppliers`, and its row moves to the label's source.
    let mut w = World::with(ImapConfig::default(), SPLIT);
    w.peers.imap.create("Archive/Sourcing", 10);
    w.d.start().unwrap();
    let sourcing = source_block("mail-me-sourcing", "akoe-forge", "mail-me", "sourcing", 60);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    assert_eq!(ids(&w.refresh()), ["k1"]);
    // Lead 12, labelled `suppliers` from its first message, and the supplier's quote.
    let lead = [
        "--to",
        SUPPLIER,
        "--subject",
        "Lead 12",
        "--label",
        "suppliers",
    ];
    let (code, sent) = w.send("lead-12", "Can you quote 40 crates?", &lead);
    assert_eq!(code, 0, "{sent}");
    let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
    let id = data
        .lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .expect("the mail carries its Message-ID")
        .trim()
        .to_owned();
    let quote = to_owner(
        "<q1@supplier.example.org>",
        SUPPLIER,
        "Re: Lead 12",
        "Four euros a crate.",
    )
    .in_reply_to(&id)
    .references(&id);
    w.deliver("INBOX", &quote, &from_now(60));
    // Each thread is answered by one source only.
    let direct = w.refresh();
    assert_eq!(
        ids(&direct),
        ["k1"],
        "the labelled lead is not the direct source's"
    );
    assert!(find(&direct, "k1").get("room").is_none());
    let rooms = w.messages_of(&sourcing).unwrap();
    assert_eq!(
        ids(&rooms),
        ["k2"],
        "the direct thread is not the label's source's"
    );
    assert_eq!(find(&rooms, "k2")["room"], SUPPLIERS);
    // The owner's labelled reply on k1 moves it to the label's source, under the same id.
    let target = descriptor(find(&direct, "k1")).to_string();
    let labelled = ["--reply-to", &target, "--label", "suppliers"];
    let (code, sent) = w.send("k1-label", "Ten.", &labelled);
    assert_eq!(code, 0, "{sent}");
    assert_eq!(
        ids(&w.refresh()),
        Vec::<String>::new(),
        "k1 left the direct source"
    );
    let rooms = w.messages_of(&sourcing).unwrap();
    let mut held = ids(&rooms);
    held.sort();
    assert_eq!(held, ["k1", "k2"]);
    let k1 = find(&rooms, "k1");
    assert_eq!(k1["room"], SUPPLIERS);
    assert_eq!(words(k1), ["How many?", "Ten."]);
}

#[test]
fn a_thread_settled_under_one_source_and_labelled_later_is_reported_whole_by_the_other() {
    // §FS-interfaces.3.3: a settled thread "stays in every `messages` answer, whole";
    // §FS-names.6: its first label moves it to the label's source, which reads it whole.
    let mut w = World::with(ImapConfig::default(), SPLIT);
    w.peers.imap.create("Archive/Sourcing", 10);
    w.d.start().unwrap();
    let sourcing = source_block("mail-me-sourcing", "akoe-forge", "mail-me", "sourcing", 60);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    assert_eq!(ids(&w.refresh()), ["k1"]);
    // Settled under the direct source, into its archive, Archive.
    let (code, out, err) = w.settle("k1");
    assert_eq!((code, out.trim(), err.as_str()), (0, "{}", ""));
    let count = |f: &str| w.peers.imap.folder(f).unwrap().messages.len();
    assert_eq!((count("INBOX"), count("Archive")), (0, 1));
    let shown = w.refresh();
    assert_eq!(words(find(&shown, "k1")), ["How many?"]);
    // The owner's labelled reply moves k1 to the label's source, which reads Archive too.
    let target = descriptor(find(&shown, "k1")).to_string();
    let labelled = ["--reply-to", &target, "--label", "suppliers"];
    let (code, sent) = w.send("k1-label", "Ten.", &labelled);
    assert_eq!(code, 0, "{sent}");
    assert_eq!(ids(&w.refresh()), Vec::<String>::new());
    let rooms = w.messages_of(&sourcing).unwrap();
    assert_eq!(ids(&rooms), ["k1"]);
    let k1 = find(&rooms, "k1");
    assert_eq!(k1["room"], SUPPLIERS);
    assert_eq!(words(k1), ["How many?", "Ten."], "{k1:#}");
}

/// [`SPLIT`], with the label's source also reading `Suppliers`, where a server
/// rule files the suppliers' mail; the direct source reads INBOX alone.
const SPLIT_FOLDERS: &str = r#"name = "all"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
labels = "none"

[[scope]]
provider = "mail-me-sourcing"
name = "sourcing"
folders = ["INBOX", "Suppliers"]
sent = "Sent"
archive = "Archive/Sourcing"
selection = "all-delivered"
labels = ["suppliers"]
"#;

#[test]
fn a_mail_moved_into_a_folder_only_the_other_source_reads_is_still_the_one_a_reply_answers() {
    // §FS-sending.11.1: "A mail moved to another folder the scope reads ... is not
    // deleted", and the reply "still answers the newest message the last answer
    // showed", though the direct source, which never reads Suppliers, read since.
    let mut w = World::with(ImapConfig::default(), SPLIT_FOLDERS);
    w.peers.imap.create("Archive/Sourcing", 10);
    w.peers.imap.create("Suppliers", 11);
    w.d.start().unwrap();
    let sourcing = source_block("mail-me-sourcing", "akoe-forge", "mail-me", "sourcing", 60);
    let lead = [
        "--to",
        SUPPLIER,
        "--subject",
        "Lead 12",
        "--label",
        "suppliers",
    ];
    let (code, sent) = w.send("lead-12", "Can you quote 40 crates?", &lead);
    assert_eq!(code, 0, "{sent}");
    let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
    let id = data
        .lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .expect("the mail carries its Message-ID")
        .trim()
        .to_owned();
    let bo = "Bo <bo@supplier.example.org>";
    let quote = to_owner(
        "<q1@supplier.example.org>",
        bo,
        "Re: Lead 12",
        "Four euros.",
    )
    .in_reply_to(&id)
    .references(&id);
    let at = from_now(60);
    let uid = w.deliver("INBOX", &quote, &at);
    let rooms = w.messages_of(&sourcing).unwrap();
    let k1 = find(&rooms, "k1");
    assert_eq!(words(k1), ["Can you quote 40 crates?", "Four euros."]);
    // A server rule files Bo's quote into Suppliers; the direct source reads next.
    w.peers.imap.expunge("INBOX", uid);
    w.deliver("Suppliers", &quote, &at);
    assert_eq!(ids(&w.refresh()), Vec::<String>::new());
    let target = descriptor(k1).to_string();
    let (code, sent) = w.send("k1-reply", "Forty, then.", &["--reply-to", &target]);
    assert_eq!(code, 0, "{sent}");
    let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[1].data).into_owned();
    for line in [
        "In-Reply-To: <q1@supplier.example.org>",
        "To: bo@supplier.example.org",
    ] {
        assert!(data.contains(line), "no {line:?} in {data}");
    }
}

/// [`SPLIT`], with the label's source declaring `sent` as given, or none.
pub(super) fn split_sent(sent: Option<&str>) -> String {
    let sent = sent
        .map(|s| format!("sent = \"{s}\"\n"))
        .unwrap_or_default();
    format!(
        "name = \"all\"\nfolders = [\"INBOX\"]\nsent = \"Sent\"\narchive = \"Archive\"\n\
         selection = \"all-delivered\"\nlabels = \"none\"\n\n[[scope]]\n\
         provider = \"mail-me-sourcing\"\nname = \"sourcing\"\nfolders = [\"INBOX\"]\n{sent}\
         archive = \"Archive/Sourcing\"\nselection = \"all-delivered\"\nlabels = [\"suppliers\"]\n"
    )
}

#[test]
fn the_owners_reply_stays_in_its_row_whatever_sent_folder_the_label_source_declares() {
    // §FS-record.7.3: `sent` is each scope's own, and every scope's read lists the Sent
    // folder Akoe files into, so the other source's refresh never takes the owner's reply
    // out of the label's row (§FS-record.6.1).
    for sent in [None, Some("Sent/Sourcing")] {
        let mut w = World::with(ImapConfig::default(), &split_sent(sent));
        w.peers.imap.create("Archive/Sourcing", 10);
        w.peers.imap.create("Sent/Sourcing", 12);
        w.d.start().unwrap();
        let sourcing = source_block("mail-me-sourcing", "akoe-forge", "mail-me", "sourcing", 60);
        let lead = [
            "--to",
            SUPPLIER,
            "--subject",
            "Lead 12",
            "--label",
            "suppliers",
        ];
        let (code, out) = w.send("lead-12", "Can you quote 40 crates?", &lead);
        assert_eq!(code, 0, "{out}");
        let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
        let id = data
            .lines()
            .find_map(|l| l.strip_prefix("Message-ID: "))
            .expect("the mail carries its Message-ID")
            .trim()
            .to_owned();
        let quote = to_owner(
            "<q1@supplier.example.org>",
            SUPPLIER,
            "Re: Lead 12",
            "Four euros a crate.",
        )
        .in_reply_to(&id)
        .references(&id);
        w.deliver("INBOX", &quote, &from_now(60));
        let rooms = w.messages_of(&sourcing).unwrap();
        let target = descriptor(find(&rooms, "k1")).to_string();
        let (code, out) = w.send("k1-reply", "Forty, then.", &["--reply-to", &target]);
        assert_eq!(code, 0, "{out}");
        let shown = words(find(&w.messages_of(&sourcing).unwrap(), "k1"));
        assert_eq!(shown.len(), 3, "{shown:?}");
        // The direct source's read finds both of the owner's mails in Sent, held by the label.
        assert_eq!(ids(&w.refresh()), Vec::<String>::new());
        let rooms = w.messages_of(&sourcing).unwrap();
        let k1 = find(&rooms, "k1");
        assert_eq!(words(k1), shown, "sent = {sent:?}: {k1:#}");
        let reply = messages_of(k1).iter().find(|m| m["text"] == "Forty, then.");
        assert_eq!(reply.map(|m| &m["mine"]), Some(&json!(true)), "{k1:#}");
    }
}

#[test]
fn a_reply_answers_the_owners_mail_filed_in_the_label_sources_own_sent() {
    // §FS-sending.11.1: "The newest message is the newest one the answer shows", and a
    // reply to the owner's own goes "to that message's `To`, with its `Cc` as Cc";
    // §FS-record.7.3: the label's source reads its own `sent`, where the phone filed it.
    let mut w = World::with(ImapConfig::default(), &split_sent(Some("Sent/Sourcing")));
    w.peers.imap.create("Archive/Sourcing", 10);
    w.peers.imap.create("Sent/Sourcing", 12);
    w.d.start().unwrap();
    let sourcing = source_block("mail-me-sourcing", "akoe-forge", "mail-me", "sourcing", 60);
    let lead = [
        "--to",
        SUPPLIER,
        "--subject",
        "Lead 12",
        "--label",
        "suppliers",
    ];
    let (code, out) = w.send("lead-12", "Can you quote 40 crates?", &lead);
    assert_eq!(code, 0, "{out}");
    let data = String::from_utf8_lossy(&w.peers.smtp.submissions()[0].data).into_owned();
    let id = data
        .lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .expect("the mail carries its Message-ID")
        .trim()
        .to_owned();
    let q1 = "<q1@supplier.example.org>";
    let quote = to_owner(q1, SUPPLIER, "Re: Lead 12", "Four euros a crate.")
        .in_reply_to(&id)
        .references(&id);
    w.deliver("INBOX", &quote, &from_now(60));
    // The owner answers from the phone, copying Cy; the phone files it in Sent/Sourcing.
    let cy = "cy@example.com";
    let p1 = "<p1@example.org>";
    let answer = Mail::new()
        .id(p1)
        .from(OWNER)
        .to(SUPPLIER)
        .cc(cy)
        .subject("Re: Lead 12")
        .date("Tue, 01 Dec 2026 09:00:00 +0000")
        .in_reply_to(q1)
        .references(&format!("{id} {q1}"))
        .text("Make it 45, and copy Cy.");
    w.deliver("Sent/Sourcing", &answer, &from_now(120));
    let rooms = w.messages_of(&sourcing).unwrap();
    let k1 = find(&rooms, "k1");
    let shown = [
        "Can you quote 40 crates?",
        "Four euros a crate.",
        "Make it 45, and copy Cy.",
    ];
    assert_eq!(words(k1), shown);
    let target = descriptor(k1).to_string();
    let (code, out) = w.send("k1-reply", "Forty-five it is.", &["--reply-to", &target]);
    assert_eq!(code, 0, "{out}");
    let sent = w.peers.smtp.submissions();
    let data = String::from_utf8_lossy(&sent[1].data).into_owned();
    assert!(data.contains(&format!("In-Reply-To: {p1}")), "{data}");
    let mut rcpt = sent[1].rcpt_to.clone();
    rcpt.sort();
    assert_eq!(rcpt, [cy, SUPPLIER], "{data}");
}
