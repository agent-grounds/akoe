//! `akoe wait` on a mail account: the conversations it names are the ones whose
//! answer moved after the cursor, Akoe's own accepted reply among what moves
//! them, whether or not a read has shown its Sent copy yet
//! (§FS-interfaces.4.4, §FS-interfaces.4.4.1).

use std::time::{Duration, Instant};

use akoe_testkit::ImapConfig;
use akoe_testkit::imap::{Action, Fault};
use serde_json::{Value, json};

use super::world::{ALL_DELIVERED, SUPPLIER, World, descriptor, find, messages_of, to_owner};

/// `akoe wait` on `mail-me` after `cursor`: its exit and JSON.
fn wait(w: &World, cursor: &str) -> (i32, Value) {
    let (code, out, err) = w.akoe(&["wait", "--account", "mail-me", "--after", cursor]);
    let answer = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{code}: {err}"));
    (code, answer)
}

#[test]
fn a_reply_akoe_sent_names_its_thread_before_its_sent_copy_is_read() {
    // §FS-interfaces.4.4: "It prints the new cursor and the units that moved": Akoe's
    // reply moves k1's answer, though its Sent filing failed and no read has shown it.
    let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    w.peers.imap.fault(Fault::new(
        "APPEND",
        Action::No("[OVERQUOTA] try later".into()),
    ));
    w.d.start().unwrap();
    let target = descriptor(find(&w.refresh(), "k1"));
    let (_, first) = wait(&w, "");
    let cursor = first["cursor"].as_str().unwrap().to_owned();
    let (code, answer) = w.reply(&target, "Ten crates.");
    assert_eq!(answer["status"], "accepted", "{code}: {answer}");
    let until = Instant::now() + Duration::from_secs(10);
    while w.peers.imap.log().count("APPEND") == 0 {
        assert!(Instant::now() < until, "timed out waiting for the filing");
        std::thread::sleep(Duration::from_millis(20));
    }
    let (code, moved) = wait(&w, &cursor);
    assert_eq!(code, 75, "no one else wrote: {moved}");
    assert_eq!(moved["conversations"], json!(["k1"]), "{moved}");
    assert_eq!(moved["inbound"], json!(false));
    // The answer did move: it shows the reply from its frozen bytes.
    let k1 = find(&w.refresh(), "k1").clone();
    assert_eq!(messages_of(&k1).len(), 2, "{k1:#}");
}
