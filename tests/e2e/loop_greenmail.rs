//! §FS-loop on an ordinary IMAP server: `mail-me` paired to a GreenMail
//! container, the network layer's mail server, and the pinned ephor driving
//! it, where every other loop test runs on the test kit's scripted servers.
//! The supplier's mail, delivered over SMTP, is read at the next refresh
//! (§FS-loop.2). A reply typed in `ephor reply` is posted through
//! `akoe-forge reply` and accepted (§FS-loop.3.2), reaches the supplier's
//! mailbox, is filed in Sent (§FS-sending.11) and is read back as the
//! owner's (§FS-loop.3.3). A reply the owner's phone, a second IMAP client,
//! APPENDs to Sent is recorded as the owner's and stops the row waiting,
//! with nothing sent through Akoe (§FS-record.6.1). `s` moves the thread to
//! Archive, ephor marks it done, and the supplier's next mail brings it back
//! (§FS-interfaces.3.3).
//!
//! It needs both layers, GreenMail (`AKOE_NETWORK_TESTS=1`) and the pinned
//! ephor (`AKOE_EPHOR_SRC`), and says it is skipped, beside its `ok`, naming
//! the first switch it lacks. It asks for the network layer first, so a run
//! that sets `AKOE_EPHOR_REQUIRED=1` without it skips rather than fails.

mod world;

use akoe_rpc::exit;
use serde_json::json;

use crate::greenmail::SUPPLIER;
use crate::loop_contract::{self, reply_calls};
use crate::loop_settle::unread;
use crate::loop_world::{OWNER, said};
use world::{NETWORK_ENV, OnGreenMail, ROW, next_second, on_greenmail};

const O12: &str = "<o12@supplier.example.org>";
const O13: &str = "<o13@supplier.example.org>";
const O14: &str = "<o14@supplier.example.org>";
const P1: &str = "<p1@example.org>";
const REPLY: &str = "Thanks, confirmed.";

fn texts(pairs: &[(bool, &str)]) -> Vec<(bool, String)> {
    pairs.iter().map(|(m, t)| (*m, (*t).to_owned())).collect()
}

#[test]
fn a_supplier_thread_on_greenmail_goes_round_the_loop_until_settle_archives_it() {
    let Some(mut gm) = on_greenmail("loop_greenmail") else {
        return;
    };

    // §FS-loop.2: the supplier's mail reaches the server over SMTP; the next refresh reads it.
    gm.supplier_writes(O12, "Order 12", "Can you confirm order 12?", &[]);
    assert!(
        gm.w.row(ROW).is_none(),
        "ephor shows nothing it has not fetched"
    );
    gm.w.refreshed();
    let row = gm.w.listed(ROW);
    assert_eq!(
        (&row["project"], &row["title"]),
        (&json!("supplier"), &json!("Order 12"))
    );
    assert!(gm.waiting(), "{row}");
    let thread = gm.thread();
    assert_eq!(thread["awaits_reader"], true, "{row}");
    assert_eq!(thread["reply"]["generation"], 1, "{row}");
    assert_eq!(unread(&gm.w), 1);

    // §FS-loop.3.2: the owner types the answer; Akoe sends it once, as Reply All.
    let out = gm.w.reply(ROW, Some(REPLY));
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("reply posted"), "{}", said(&out));
    next_second();
    let call = reply_calls(&gm.w.forge_log())
        .pop()
        .expect("ephor ran akoe-forge reply");
    assert_eq!(call.answer, Some(json!({"status": "accepted"})));
    assert_eq!(call.request["target"], thread["reply"]);
    assert_eq!(call.request["text"], REPLY);
    gm.holds(SUPPLIER.0, "INBOX", 1);
    let sent = gm
        .ids(SUPPLIER.0, "INBOX")
        .pop()
        .expect("the reply's Message-ID");
    assert!(sent.starts_with("<akoe."), "Akoe set the id: {sent}");

    // §FS-sending.11: Akoe files its copy in Sent, which GreenMail does not do itself.
    gm.holds(OWNER, "Sent", 1);
    assert_eq!(gm.ids(OWNER, "Sent"), std::slice::from_ref(&sent));

    // §FS-loop.3.3: the refresh reads the copy back as the owner's; the row stops waiting.
    gm.w.refreshed();
    assert_eq!(
        gm.messages(),
        texts(&[(false, "Can you confirm order 12?"), (true, REPLY)])
    );
    assert!(!gm.waiting(), "{}", gm.w.listed(ROW));
    assert!(gm.thread().get("awaits_reader").is_none());
    assert_eq!(
        gm.thread()["reply"]["generation"],
        2,
        "the copy moves it no further"
    );
    let op = gm.w.akoe_json(&["operation", "--account", "mail-me", "1"]);
    assert_eq!(op["outcome"], "accepted", "{op}");
    assert_eq!(op["evidence"], json!([op["native_id"]]), "read back: {op}");

    // The supplier answers the owner's reply, and the row waits again.
    let refs = [O12, sent.as_str()];
    gm.supplier_writes(O13, "Re: Order 12", "Can we ship Thursday?", &refs);
    gm.w.refreshed();
    assert!(gm.waiting(), "{}", gm.w.listed(ROW));
    assert_eq!(gm.thread()["reply"]["generation"], 3);

    // §FS-record.6.1: the phone files the owner's answer in Sent; the next refresh
    // reports it as the owner's, and the row no longer waits.
    let refs = [O12, sent.as_str(), O13];
    gm.phone_files(P1, "Re: Order 12", "Thursday it is.", &refs);
    assert_eq!(gm.count(OWNER, "Sent"), 2);
    assert!(gm.waiting(), "ephor shows what it last fetched");
    gm.w.refreshed();
    let thread = gm.thread();
    let last = thread["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(
        (&last["author"], &last["mine"]),
        (&json!(OWNER), &json!(true)),
        "{thread}"
    );
    assert_eq!(last["text"].as_str().unwrap().trim_end(), "Thursday it is.");
    assert!(!gm.waiting(), "{}", gm.w.listed(ROW));
    assert!(thread.get("awaits_reader").is_none(), "{thread}");
    assert_eq!(
        thread["reply"]["generation"], 4,
        "observed, it moves the thread"
    );
    // Nothing went through Akoe: no call, no operation, no mail to the supplier.
    assert_eq!(reply_calls(&gm.w.forge_log()).len(), 1);
    assert_eq!(
        gm.w.akoe(&["operation", "--account", "mail-me", "2"]).0,
        i32::from(exit::NOT_FOUND)
    );
    assert_eq!(gm.count(SUPPLIER.0, "INBOX"), 1);

    // §FS-interfaces.3.3: `s` moves the thread to Archive and ephor marks it done.
    let settled = gm.w.json(&["settle", ROW]);
    assert_eq!(settled, json!({"ok": true, "says": "✓ settled at mail-me"}));
    let call = loop_contract::calls(&gm.w.forge_log())
        .into_iter()
        .find(|c| c.cmd == "settle")
        .expect("ephor ran akoe-forge settle");
    assert_eq!(
        (&call.request["target"], &call.answer),
        (&json!("k1"), &Some(json!({})))
    );
    let folders = |gm: &OnGreenMail| ["INBOX", "Archive", "Sent"].map(|f| gm.count(OWNER, f));
    assert_eq!(
        folders(&gm),
        [0, 2, 2],
        "the supplier's two moved; Sent stays"
    );
    let mut archived = gm.ids(OWNER, "Archive");
    archived.sort();
    assert_eq!(archived, [O12, O13]);
    assert_eq!(unread(&gm.w), 0);
    gm.w.refreshed();
    assert_eq!(unread(&gm.w), 0, "Akoe keeps reporting it, unmoved");
    assert_eq!(
        gm.thread()["reply"],
        thread["reply"],
        "same id and generation"
    );
    assert_eq!(gm.messages().len(), 4);

    // The supplier's next mail lands in INBOX, joins `k1`, and brings the row back.
    let refs = [O12, sent.as_str(), O13, P1];
    gm.supplier_writes(O14, "Re: Order 12", "Shipped.", &refs);
    gm.w.refreshed();
    assert_eq!(
        gm.messages(),
        texts(&[
            (false, "Can you confirm order 12?"),
            (true, REPLY),
            (false, "Can we ship Thursday?"),
            (true, "Thursday it is."),
            (false, "Shipped."),
        ])
    );
    assert!(gm.waiting(), "{}", gm.w.listed(ROW));
    assert_eq!(unread(&gm.w), 1);
    assert_eq!(folders(&gm), [1, 2, 2]);
    assert!(gm.w.check() > 0);
}

#[test]
fn a_loop_on_greenmail_with_the_network_switch_unset_says_it_skipped_beside_its_ok() {
    // §FS-loop: with ephor at hand and the loop required, it still skips without GreenMail.
    let test = "loop_greenmail::a_supplier_thread_on_greenmail_goes_round_the_loop_until_settle_archives_it";
    let shown = akoe_testkit::skip::rerun(test, &[NETWORK_ENV]);
    assert!(
        shown.contains("skipped loop_greenmail: the network layer runs with AKOE_NETWORK_TESTS=1"),
        "{shown}"
    );
}
