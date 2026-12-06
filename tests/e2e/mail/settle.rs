//! `settle` on the synthetic IMAP account: the thread is moved to the
//! archive folder on a connection of its own, by `SELECT` and `UID MOVE` and
//! never a `STORE`; `{}` is printed, again for a thread already there; the
//! next answer reports the thread unchanged, and a later reply filed in the
//! archive still arrives; an account whose scope reads no archive folder, or
//! a server without `MOVE`, refuses with ephor's line, and a move the server
//! refuses names the server's reason; a row whose thread another source of
//! the account holds now is not found, and nothing moves
//! (§FS-interfaces.3.3, §FS-interfaces.3.3.1, §FS-record.1.1).

use akoe_testkit::ImapConfig;
use akoe_testkit::ephor::source_block;
use akoe_testkit::imap::{Action, Fault};

use super::world::{
    ALL_DELIVERED, SUPPLIER, World, descriptor, find, from_now, ids, to_owner, words,
};

/// `mail-me` split by label room, each scope with an archive of its own; the
/// `all` scope, declared first, holds the threads in no label room.
pub(super) const SPLIT: &str = r#"name = "all"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
labels = "none"

[[scope]]
provider = "mail-me-sourcing"
name = "sourcing"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive/Sourcing"
selection = "all-delivered"
labels = ["suppliers"]
"#;

#[test]
fn s_moves_the_thread_to_archive_and_the_suppliers_reply_brings_it_back() {
    // §FS-interfaces.3.3: settle k1 prints {}; two days later the reply arrives in k1.
    let w = World::started();
    let first = to_owner(
        "<a1@supplier.example.org>",
        SUPPLIER,
        "Crates",
        "Ten crates?",
    );
    w.deliver("INBOX", &first, "2026-12-01T09:00:00Z");
    let second = to_owner(
        "<a2@supplier.example.org>",
        SUPPLIER,
        "Re: Crates",
        "Or twelve?",
    )
    .in_reply_to("<a1@supplier.example.org>");
    w.deliver("INBOX", &second, "2026-12-01T09:05:00Z");
    let before = w.refresh();
    assert_eq!(ids(&before), ["k1"]);
    let reads = w.peers.imap.log().connections();
    let (code, out, err) = w.settle("k1");
    assert_eq!((code, out.trim()), (0, "{}"), "{err}");
    assert!(w.peers.imap.folder("INBOX").unwrap().messages.is_empty());
    assert_eq!(w.peers.imap.folder("Archive").unwrap().messages.len(), 2);
    // The move is on a connection of its own, which no read used.
    let log = w.peers.imap.log();
    let mover = log.connection_of("UID MOVE").expect("the move is logged");
    assert!(!reads.contains(&mover));
    let lines = log.on(mover);
    assert!(lines.iter().any(|l| l == "SELECT \"INBOX\""), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.ends_with("\"Archive\"")),
        "{lines:?}"
    );
    assert_eq!(
        log.count("STORE") + log.count("UID STORE"),
        0,
        "{:?}",
        log.lines()
    );
    // A settle that timed out is asked again, and answers {} once more.
    let (code, out, _) = w.settle("k1");
    assert_eq!((code, out.trim()), (0, "{}"));
    // The thread stays in the answer, whole, with the same id and descriptor.
    let after = w.refresh();
    assert_eq!(ids(&after), ["k1"]);
    assert_eq!(words(find(&after, "k1")), words(find(&before, "k1")));
    assert_eq!(
        descriptor(find(&after, "k1")),
        descriptor(find(&before, "k1"))
    );
    let reply = to_owner(
        "<a3@supplier.example.org>",
        SUPPLIER,
        "Re: Crates",
        "Shipped.",
    )
    .in_reply_to("<a2@supplier.example.org>");
    w.deliver("Archive", &reply, "2026-12-03T09:00:00Z");
    let back = w.refresh();
    assert_eq!(ids(&back), ["k1"]);
    assert_eq!(
        words(find(&back, "k1")),
        ["Ten crates?", "Or twelve?", "Shipped."]
    );
    assert_eq!(w.peers.smtp.submissions().len(), 0);
}

#[test]
fn settle_is_refused_without_an_archive_folder_or_move_and_nothing_moves() {
    // §FS-interfaces.3.3.1: the refusal's line names the account and why.
    let no_archive = ALL_DELIVERED.replace("archive = \"Archive\"\n", "");
    let no_move = ImapConfig {
        offers_move: false,
        ..ImapConfig::default()
    };
    let cases = [
        (
            World::with(ImapConfig::default(), &no_archive),
            "mail-me: refused: settle: no archive folder in this account's scope",
        ),
        (
            World::with(no_move, ALL_DELIVERED),
            "mail-me: refused: settle: this IMAP server does not offer MOVE",
        ),
    ];
    for (mut w, line) in cases {
        let first = to_owner(
            "<a1@supplier.example.org>",
            SUPPLIER,
            "Crates",
            "Ten crates?",
        );
        w.deliver("INBOX", &first, "2026-12-01T09:00:00Z");
        w.d.start().unwrap();
        let before = w.refresh();
        let (code, out, err) = w.settle("k1");
        assert_eq!((code, out.as_str(), err.as_str()), (1, "", line));
        assert_eq!(w.peers.imap.folder("INBOX").unwrap().messages.len(), 1);
        let log = w.peers.imap.log();
        assert_eq!(
            log.count("SELECT") + log.count("UID MOVE"),
            0,
            "{:?}",
            log.lines()
        );
        assert_eq!(w.refresh(), before, "the next answer is unchanged");
    }
}

#[test]
fn a_move_the_server_refuses_says_the_server_s_reason_and_nothing_moves() {
    // §FS-interfaces.3.3.1: `the server refused the move: <the server's reason>`.
    let w = World::started();
    let first = to_owner(
        "<a1@supplier.example.org>",
        SUPPLIER,
        "Crates",
        "Ten crates?",
    );
    w.deliver("INBOX", &first, "2026-12-01T09:00:00Z");
    let before = w.refresh();
    assert_eq!(ids(&before), ["k1"]);
    let full = Action::No("[OVERQUOTA] Archive is over quota".into());
    w.peers.imap.fault(Fault::new("UID MOVE", full));
    let (code, out, err) = w.settle("k1");
    let line = "mail-me: refused: settle: the server refused the move: \
                [OVERQUOTA] Archive is over quota";
    assert_eq!((code, out.as_str(), err.as_str()), (1, "", line));
    assert_eq!(w.peers.imap.folder("INBOX").unwrap().messages.len(), 1);
    assert!(w.peers.imap.folder("Archive").unwrap().messages.is_empty());
    assert_eq!(w.refresh(), before, "the next answer is unchanged");
}

#[test]
fn s_moves_the_thread_into_the_archive_of_the_requests_own_source() {
    // §FS-interfaces.3.3.1: settle on mail-me-sourcing moves into Archive/Sourcing,
    // never into Archive, the archive of the scope declared first.
    let mut w = World::with(ImapConfig::default(), SPLIT);
    w.peers.imap.create("Archive/Sourcing", 10);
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
    let quote = to_owner(
        "<q1@supplier.example.org>",
        SUPPLIER,
        "Re: Lead 12",
        "Four euros a crate.",
    )
    .in_reply_to(&id)
    .references(&id);
    w.deliver("INBOX", &quote, &from_now(60));
    let before = w.messages_of(&sourcing).unwrap();
    assert_eq!(ids(&before), ["k1"]);
    let (code, out, err) = w.settle_in(&sourcing, "k1");
    assert_eq!((code, out.trim()), (0, "{}"), "{err}");
    let count = |f: &str| w.peers.imap.folder(f).unwrap().messages.len();
    assert_eq!(
        (count("INBOX"), count("Archive"), count("Archive/Sourcing")),
        (0, 0, 1)
    );
    // The thread stays in its own source's answer, whole, under the same id.
    let after = w.messages_of(&sourcing).unwrap();
    assert_eq!(ids(&after), ["k1"]);
    assert_eq!(words(find(&after, "k1")), words(find(&before, "k1")));
    assert_eq!(
        descriptor(find(&after, "k1")),
        descriptor(find(&before, "k1"))
    );
}

#[test]
fn settle_on_a_row_whose_thread_another_source_holds_now_moves_nothing() {
    // §FS-interfaces.3.3.1: the request's source must hold the thread; mail-me:k1,
    // labelled `suppliers` since it was shown, is mail-me-sourcing:k1 now.
    let mut w = World::with(ImapConfig::default(), SPLIT);
    w.peers.imap.create("Archive/Sourcing", 10);
    w.d.start().unwrap();
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    let shown = w.refresh();
    assert_eq!(ids(&shown), ["k1"]);
    let target = descriptor(find(&shown, "k1")).to_string();
    let labelled = ["--reply-to", &target, "--label", "suppliers"];
    let (code, sent) = w.send("k1-label", "Ten.", &labelled);
    assert_eq!(code, 0, "{sent}");
    let (code, out, err) = w.settle("k1");
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            1,
            "",
            "mail-me: failed: no such conversation: mail-me:k1 (it is mail-me-sourcing:k1 now)"
        )
    );
    let count = |f: &str| w.peers.imap.folder(f).unwrap().messages.len();
    assert_eq!(
        (count("INBOX"), count("Archive"), count("Archive/Sourcing")),
        (1, 0, 0)
    );
    assert_eq!(w.peers.imap.log().count("UID MOVE"), 0);
    // The source holding it still reads it whole.
    let sourcing = source_block("mail-me-sourcing", "akoe-forge", "mail-me", "sourcing", 60);
    let held = w.messages_of(&sourcing).unwrap();
    assert_eq!(ids(&held), ["k1"]);
    assert_eq!(words(find(&held, "k1")), ["How many?", "Ten."]);
}
