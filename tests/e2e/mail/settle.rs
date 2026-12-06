//! `settle` on the synthetic IMAP account: the thread is moved to the
//! archive folder on a connection of its own, by `SELECT` and `UID MOVE` and
//! never a `STORE`; `{}` is printed, again for a thread already there; the
//! next answer reports the thread unchanged, and a later reply filed in the
//! archive still arrives; an account whose scope reads no archive folder, or
//! a server without `MOVE`, refuses with ephor's line (§FS-interfaces.3.3,
//! §FS-interfaces.3.3.1, §FS-record.1.1).

use akoe_testkit::ImapConfig;

use super::world::{ALL_DELIVERED, SUPPLIER, World, descriptor, find, ids, to_owner, words};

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
