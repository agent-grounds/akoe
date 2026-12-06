//! §FS-sending.6's five cases on the real mail adapter: the supplier thread at
//! generation 3 on the test kit's IMAP server, ephor's exact JSON through
//! `akoe-forge reply`, and the attempts counted from the SMTP server's own
//! log, one `MAIL FROM` per submission. ephor's change E6a is played as ephor
//! plays it: a draft's saved target and a typed reply's pending intent are
//! what it sends again, never a later refresh's descriptor.

use std::time::{Duration, Instant};

use akoe_testkit::Mail;
use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::smtp::{Reaction, SmtpFault, Step};
use serde_json::{Value, json};

use super::world::{OWNER, SUPPLIER, World, descriptor, find, from_now, messages_of, words};

/// The supplier thread: the supplier asks, the owner answered from another
/// client, filed in Sent, and the supplier asks again; three messages, so its
/// generation is 3.
const THREAD: [&str; 3] = [
    "<o1@supplier.example.org>",
    "<o2@example.org>",
    "<o3@supplier.example.org>",
];

/// `mail-me` started on the supplier thread, read by ephor's refresh: the
/// saved target, at generation 3.
fn supplier_thread() -> (World, Value) {
    let w = World::started();
    let ask = Mail::new()
        .id(THREAD[0])
        .from(SUPPLIER)
        .to(OWNER)
        .subject("Order 12")
        .date("Tue, 01 Dec 2026 09:14:00 +0000")
        .text("Order 12: ten crates.");
    w.deliver("INBOX", &ask, "2026-12-01T09:14:00Z");
    let phone = reply_to(THREAD[1], OWNER, SUPPLIER, &THREAD[..1])
        .date("Tue, 01 Dec 2026 10:02:00 +0000")
        .text("Can you do Thursday?");
    w.deliver("Sent", &phone, "2026-12-01T10:02:00Z");
    let again = reply_to(THREAD[2], SUPPLIER, OWNER, &THREAD[..2])
        .date("Tue, 01 Dec 2026 11:30:00 +0000")
        .text("Thursday works. Confirm?");
    w.deliver("INBOX", &again, "2026-12-01T11:30:00Z");
    let saved = refreshed(&w, 3);
    (w, saved)
}

/// A mail `id` from `from` to `to`, in reply to the last of `refs`.
fn reply_to(id: &str, from: &str, to: &str, refs: &[&str]) -> Mail {
    Mail::new()
        .id(id)
        .from(from)
        .to(to)
        .subject("Re: Order 12")
        .in_reply_to(refs[refs.len() - 1])
        .references(&refs.join(" "))
}

/// A refresh of `k1`, its descriptor's generation checked.
fn refreshed(w: &World, generation: u64) -> Value {
    let target = descriptor(find(&w.refresh(), "k1"));
    assert_eq!(target["generation"], generation, "{target}");
    target
}

/// The supplier answers the owner's reply, operation 1, by its Message-ID:
/// "See you Monday", which moves the thread on.
fn supplier_writes(w: &World) {
    let own = operation(w, 1)["native_id"].as_str().unwrap().to_owned();
    let refs = [THREAD[0], THREAD[1], THREAD[2], own.as_str()];
    let monday = reply_to("<o4@supplier.example.org>", SUPPLIER, OWNER, &refs)
        .date("Tue, 01 Dec 2026 15:00:00 +0000")
        .text("See you Monday");
    w.deliver("INBOX", &monday, &from_now(1));
}

/// How many submissions reached the SMTP server: the envelopes its log holds,
/// each of which carried a message to its final dot.
fn submissions(w: &World) -> usize {
    let log = w.peers.smtp.log();
    let envelopes = log.count("MAIL FROM");
    let messages = w.peers.smtp.submissions().len();
    assert_eq!(envelopes, messages, "{:?}", log.lines());
    envelopes
}

/// What `akoe-forge reply` prints for an accepted reply.
fn accepted() -> (i32, Value) {
    (0, json!({"status": "accepted"}))
}

/// `akoe operation --account mail-me <n>`.
fn operation(w: &World, n: u64) -> Value {
    w.akoe_json(&["operation", "--account", "mail-me", &n.to_string()])
}

/// Waits up to ten seconds for Akoe to file `n` copies in Sent beside the
/// owner's own (§FS-sending.11.1).
fn filed(w: &World, n: usize) {
    let until = Instant::now() + Duration::from_secs(10);
    let count = || w.peers.imap.folder("Sent").map_or(0, |f| f.messages.len());
    while count() < n + 1 {
        assert!(
            Instant::now() < until,
            "timed out waiting for {n} Sent copies"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn case_a_a_lost_acknowledgement_is_answered_from_the_ledger() {
    // §FS-sending.6 (a): the saved target, generation 3, same text; 1 attempt.
    let (w, saved) = supplier_thread();
    // Accepted as the first operation; this answer is the one ephor loses.
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), accepted());
    filed(&w, 1);
    refreshed(&w, 4);
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), accepted());
    assert_eq!(submissions(&w), 1);
}

#[test]
fn case_b_a_repeat_typed_on_purpose_after_a_refresh_is_sent() {
    // §FS-sending.6 (b): the current target, generation 4, same text; 2 attempts.
    let (w, first) = supplier_thread();
    assert_eq!(w.reply(&first, "Thanks"), accepted());
    // Akoe files its copy in Sent; read back, it is operation 1's own message
    // by the Message-ID Akoe set, and does not count twice (§FS-sending.4).
    filed(&w, 1);
    let rows = w.refresh();
    let k1 = find(&rows, "k1");
    assert_eq!(words(k1).last().map(String::as_str), Some("Thanks"));
    assert_eq!(messages_of(k1).len(), 4, "{k1:#}");
    let current = descriptor(k1);
    assert_eq!(current["generation"], 4, "{current}");
    assert_eq!(w.reply(&current, "Thanks"), accepted());
    assert_eq!(submissions(&w), 2, "as intended");
    // The repeat answers the owner's first "Thanks", to the supplier (§FS-sending.11.1).
    let own = operation(&w, 1)["native_id"].as_str().unwrap().to_owned();
    let second = &w.peers.smtp.submissions()[1];
    assert_eq!(second.rcpt_to, [SUPPLIER], "{second:?}");
    let data = String::from_utf8_lossy(&second.data);
    assert!(data.contains(&format!("In-Reply-To: {own}")), "{data}");
    for n in [1, 2] {
        let op = operation(&w, n);
        assert_eq!(op["outcome"], "accepted", "{op}");
    }
}

#[test]
fn case_c_an_unknown_is_held_and_asked_again_answers_unknown() {
    // §FS-sending.6 (c): ephor holds the saved send; asked again, unknown; 1 attempt.
    let (w, saved) = supplier_thread();
    // The connection drops after the final dot, before the server answers.
    w.peers
        .smtp
        .fault(SmtpFault::new(Step::Message, Reaction::Drop));
    let unknown = (
        0,
        json!({"status": "unknown", "note":
            "mail-me: operation 1 may have reached the network; resolve it with akoe resolve"}),
    );
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), unknown);
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), unknown);
    assert_eq!(submissions(&w), 1);
    // A server that files what it is handed puts the message in Sent; read, it
    // moves the generation, which no acceptance moved (§FS-sending.4).
    let copy = w.peers.smtp.submissions()[0].data.clone();
    w.peers.imap.deliver("Sent", copy, &from_now(1));
    refreshed(&w, 4);
    // Asked again, the saved send is still found before the stale test.
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), unknown);
    assert_eq!(submissions(&w), 1);
    // §FS-interfaces.4: `akoe operation` exits 6 on an `unknown` one.
    let (code, op, err) = w.akoe(&["operation", "--account", "mail-me", "1"]);
    assert_eq!(code, 6, "{err}");
    let op: Value = serde_json::from_str(&op).unwrap();
    assert_eq!(op["outcome"], "unknown", "{op}");
    // §FS-sending.3: the Sent copy is evidence beside operation 1, not its resolution.
    assert_eq!(op["evidence"], json!([op["native_id"]]), "{op}");
}

#[test]
fn case_d_the_saved_target_is_found_before_the_stale_test() {
    // §FS-sending.6 (d): the supplier wrote (generation 5); the saved target still finds it.
    let (w, saved) = supplier_thread();
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), accepted());
    filed(&w, 1);
    supplier_writes(&w);
    let fresh = refreshed(&w, 5);
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), accepted());
    assert_eq!(submissions(&w), 1);
    // Without the saved target the request matches no operation: sent again.
    assert_eq!(w.reply(&fresh, "Thanks, confirmed."), accepted());
    assert_eq!(submissions(&w), 2, "why ephor saves the target");
}

#[test]
fn case_e_a_typed_reply_typed_again_sends_its_pending_intent() {
    // §FS-sending.6 (e): the pending intent's saved target, generation 3; 1 attempt.
    let (w, intent) = supplier_thread();
    // The first filing of Akoe's Sent copy fails, so the supplier answers a
    // Message-ID that no read has shown.
    w.peers.imap.fault(Fault::new(
        "APPEND",
        Action::No("[OVERQUOTA] try later".into()),
    ));
    let text = "Thanks, see you Monday";
    assert_eq!(w.reply(&intent, text), accepted());
    supplier_writes(&w);
    let rows = w.refresh();
    let k1 = find(&rows, "k1");
    assert_eq!(descriptor(k1)["generation"], 5, "{k1:#}");
    assert_eq!(words(k1)[3..], [text, "See you Monday"], "{k1:#}");
    let sent = w.peers.imap.folder("Sent").unwrap().messages.len();
    assert_eq!(sent, 1, "only the phone's copy is filed");
    assert_eq!(w.reply(&intent, text), accepted());
    assert_eq!(submissions(&w), 1);
    let op = operation(&w, 1);
    assert_eq!(op["outcome"], "accepted", "{op}");
}
