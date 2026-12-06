//! A mail moved between the folders a scope reads, as archiving or `settle`
//! moves it, is not deleted: a read cut between the two folders fails
//! (§FS-record.1.2), and a reply pressed on the last good answer still
//! answers the newest message that answer shows (§FS-sending.11.1).

use akoe_testkit::Mail;
use akoe_testkit::imap::{Action, Fault};
use serde_json::Value;

use super::world::{OWNER, SUPPLIER, World, descriptor, find, to_owner, words};

const ANA: &str = "ana@example.com";
const BO: &str = "bo@example.com";

/// The failure of a read cut before `Archive`, after `INBOX` was read whole.
const ARCHIVE_CUT: &str = "mail-me: cannot vouch: read of Archive did not finish";

/// Cuts the next read at its `EXAMINE "Archive"`; it must fail.
fn cut_before_archive(w: &World) {
    let drop = Fault::new("EXAMINE \"Archive\"", Action::Drop);
    w.peers.imap.fault(drop);
    assert_eq!(w.messages(), Err((1, ARCHIVE_CUT.to_owned())));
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

fn has_lines(data: &str, lines: &[&str]) {
    for line in lines {
        assert!(data.contains(line), "no {line:?} in {data}");
    }
}

#[test]
fn a_reply_after_a_read_cut_between_inbox_and_archive_answers_the_archived_newest_mail() {
    // §FS-sending.11.1: "The newest message is the newest one the answer shows"; the owner
    // archives Bo's mail on the phone, a read is cut before Archive (§FS-record.1.2), and
    // the reply still answers Bo, with Ana in Cc, not Ana's older mail.
    let w = World::started();
    let october = Mail::new()
        .id("<t1@example.com>")
        .from(ANA)
        .to(OWNER)
        .subject("Plans")
        .text("October plans?");
    let bo = Mail::new()
        .id("<t2@example.com>")
        .from(BO)
        .to(OWNER)
        .cc(ANA)
        .subject("Re: Plans")
        .in_reply_to("<t1@example.com>")
        .references("<t1@example.com>")
        .text("Bo here: Sunday instead?");
    w.deliver("INBOX", &october, "2026-10-20T09:00:00Z");
    let uid = w.deliver("INBOX", &bo, "2026-10-21T09:00:00Z");
    let k1 = find(&w.refresh(), "k1").clone();
    assert_eq!(words(&k1), ["October plans?", "Bo here: Sunday instead?"]);
    w.peers.imap.expunge("INBOX", uid);
    w.deliver("Archive", &bo, "2026-10-21T09:00:00Z");
    cut_before_archive(&w);
    let data = accepted_reply(&w, &k1, "Sunday works.");
    has_lines(
        &data,
        &[
            "In-Reply-To: <t2@example.com>",
            "To: bo@example.com",
            "Cc: ana@example.com",
            "Subject: Re: Plans",
        ],
    );
    assert_eq!(
        words(find(&w.refresh(), "k1")),
        [
            "October plans?",
            "Bo here: Sunday instead?",
            "Sunday works."
        ]
    );
}

#[test]
fn a_reply_after_settle_and_a_read_cut_before_archive_answers_the_settled_thread() {
    // §FS-sending.11.1, §FS-interfaces.3.3: settle moves k1 to Archive, a read is cut
    // before it (§FS-record.1.2), and the reply answers "Or twelve?" rather than being
    // refused for the newest message's headers.
    let w = World::started();
    let first = to_owner(
        "<a1@supplier.example.org>",
        SUPPLIER,
        "Crates",
        "Ten crates?",
    );
    let second = to_owner(
        "<a2@supplier.example.org>",
        SUPPLIER,
        "Re: Crates",
        "Or twelve?",
    )
    .in_reply_to("<a1@supplier.example.org>");
    w.deliver("INBOX", &first, "2026-12-01T09:00:00Z");
    w.deliver("INBOX", &second, "2026-12-01T09:05:00Z");
    let k1 = find(&w.refresh(), "k1").clone();
    let (code, out, err) = w.settle("k1");
    assert_eq!((code, out.trim()), (0, "{}"), "{err}");
    cut_before_archive(&w);
    let data = accepted_reply(&w, &k1, "Twelve.");
    has_lines(
        &data,
        &[
            "In-Reply-To: <a2@supplier.example.org>",
            "To: orders@supplier.example.org",
        ],
    );
}
