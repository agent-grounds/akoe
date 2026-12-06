//! Mail on the server that no read has observed moves no generation: a reply
//! drafted before it arrived is admitted, addressed to the newest message a
//! read observed, until a refresh, an `akoe wait` or an `akoe thread` reads
//! it (§FS-sending.4.1). Played with the real mail adapter, so admission is
//! seen not to read the server folder.

use akoe_testkit::Mail;
use serde_json::{Value, json};

use super::world::{OWNER, SUPPLIER, World, descriptor, find, to_owner};

const H: &str = "<h@supplier.example.org>";
const M: &str = "<m@supplier.example.org>";

/// The supplier's offer H, read by ephor's refresh: the draft's descriptor.
fn offer(w: &World) -> Value {
    let h = to_owner(H, SUPPLIER, "Seed potatoes", "€100 for the lot.");
    w.deliver("INBOX", &h, "2026-12-01T09:00:00Z");
    let draft = descriptor(find(&w.refresh(), "k1"));
    assert_eq!(draft["generation"], 1, "{draft}");
    draft
}

/// The supplier's newer mail M, in reply to H, put on the server and read
/// by nothing yet.
fn newer(w: &World) {
    let m = Mail::new()
        .id(M)
        .from(SUPPLIER)
        .to(OWNER)
        .subject("Re: Seed potatoes")
        .date("Tue, 01 Dec 2026 10:00:00 +0000")
        .in_reply_to(H)
        .references(H)
        .text("Make it €1,000.");
    w.deliver("INBOX", &m, "2026-12-01T10:00:00Z");
}

#[test]
fn a_reply_drafted_before_mail_no_read_observed_is_admitted_to_the_newest_observed() {
    // §FS-sending.4.1: M is on the server, unread; the draft at generation 1 goes, to H.
    let w = World::started();
    let draft = offer(&w);
    newer(&w);
    let answer = w.reply(&draft, "I accept €100");
    assert_eq!(answer, (0, json!({"status": "accepted"})));
    let sent = w.peers.smtp.submissions();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent[0].rcpt_to.iter().any(|r| r.contains(SUPPLIER)),
        "{sent:?}"
    );
    let data = String::from_utf8_lossy(&sent[0].data);
    assert!(data.contains(&format!("In-Reply-To: {H}")), "{data}");
    assert!(!data.contains(M), "M was never read: {data}");
}

#[test]
fn once_a_wait_or_a_thread_reads_the_newer_mail_the_same_draft_is_stale() {
    // §FS-sending.4.1: `akoe wait` and `akoe thread` observe M, and the draft is refused.
    for read in [
        &["wait", "--account", "mail-me", "--after", ""][..],
        &["thread", "--account", "mail-me", "k1"],
    ] {
        let w = World::started();
        let draft = offer(&w);
        newer(&w);
        let (code, _, err) = w.akoe(read);
        assert_eq!(code, 0, "{read:?}: {err}");
        let (code, answer) = w.reply(&draft, "I accept €100");
        assert_eq!(
            (code, &answer["status"]),
            (0, &json!("refused")),
            "{answer}"
        );
        let note = answer["note"].as_str().unwrap();
        let stale = format!("mail-me: stale: newer message from {SUPPLIER}: ");
        assert!(note.starts_with(&stale), "{read:?}: {note}");
        assert!(note.contains("Make it €1,000."), "{read:?}: {note}");
        assert!(w.peers.smtp.submissions().is_empty(), "{read:?}");
    }
}
