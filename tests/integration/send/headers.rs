//! A mail reply whose newest message the mail index lacks: its headers are
//! read off the actor, admission runs again with them, a read that does not
//! finish runs admission again before any refusal, and an identical request
//! waits behind a read rather than read beside it (§AR-networks.4).
//!
//! A wait made while the fake holds a read or an attempt is `within`, and is
//! asserted only once everything held is released, so a failure fails the
//! test rather than leave a reply waiting on a hold nothing releases.

use akoe_rpc::request::ReplyRequest;
use akoe_rpc::{ClientError, ErrorCode};
use akoe_testkit::{Akoed, FakeAccount};
use serde_json::{Value, json};

use super::{
    SUPPLIER, Thread, at, command, daemon, eventually, forge_reply, index_row, records, thread,
    within,
};
use crate::script::{mail, mailbox};

/// The supplier's one message.
const O1: &str = "<o1@supplier.example.org>";

/// A thread of `O1`, which the mail index lacks and the fake's mailbox holds,
/// so a reply reads its headers. The daemon must be stopped.
fn unindexed(d: &Akoed, fake: &FakeAccount) -> Thread {
    let t = thread(d, &[O1], false);
    let o1 = mail(O1, SUPPLIER, "2026-12-01T09:00:00Z", "Crates?");
    command(fake, mailbox(&[O1], vec![o1]));
    t
}

/// A reply of `text` on `t` through `akoe-forge`, to run on a thread of its own.
fn reply<'d>(d: &'d Akoed, t: &Thread, text: &'d str) -> impl FnOnce() -> (i32, Value) + Send + 'd {
    let target = t.target();
    move || forge_reply(d, target, text)
}

fn accepted() -> (i32, Value) {
    (0, json!({"status": "accepted"}))
}

#[test]
fn a_reply_whose_headers_cannot_be_read_is_refused_with_nothing_admitted() {
    // §AR-networks.4: the fake's mailbox holds no copy, so the thread's one message is
    // gone and none is left whose headers a reply could read: HeadersUnread.
    let (mut d, fake) = daemon();
    let t = thread(&d, &[O1], false);
    d.start().unwrap();
    assert_eq!(
        forge_reply(&d, t.target(), "Ten crates."),
        (
            0,
            json!({"status": "refused", "note":
            "mail-me: cannot read the newest message's headers; nothing sent"})
        )
    );
    let request = ReplyRequest {
        account: "mail-me".parse().unwrap(),
        target: t.target(),
        text: "Ten crates.".into(),
    };
    match d.client().call(request) {
        Err(ClientError::Rpc(e)) => assert_eq!(e.code, ErrorCode::CannotVouch),
        other => panic!("{other:?}"),
    }
    assert_eq!(fake.submissions().unwrap(), 0);
    let (code, _) = super::akoe_operation(&d, &["1"]);
    assert_eq!(code, 5, "nothing was admitted");
}

#[test]
fn a_row_left_in_a_folder_no_longer_read_keeps_no_newest_message_from_being_gone() {
    // §AR-networks.4: the newest message's one row is in Suppliers, a folder the scope no
    // longer reads, so no copy speaks; the header search over the declared folders finds
    // none, and that row keeps it from no mark: the reply answers the message before it.
    let (mut d, fake) = daemon();
    let o2 = "<o2@supplier.example.org>";
    let t = thread(&d, &[O1, o2], true);
    let mut store = akoe_store::Store::open(&d.store_path("mail-me")).unwrap();
    let tx = store.begin().unwrap();
    let mut row = index_row(o2, 2, at("2026-12-01T09:01:00Z"));
    tx.drop_mail_row(&row.location).unwrap();
    row.location.folder = "Suppliers".into();
    tx.put_mail_row(&row).unwrap();
    tx.commit().unwrap();
    drop(store);
    d.start().unwrap();
    assert_eq!(forge_reply(&d, t.target(), "Ten crates."), accepted());
    assert_eq!(fake.submissions().unwrap(), 1);
    assert_eq!(records(&fake, "headers").len(), 1, "one search, then gone");
}

#[test]
fn a_reply_identical_to_one_reading_headers_waits_and_joins_what_that_one_was_admitted_as() {
    // §AR-networks.4: an identical request that needs the headers too does not fetch
    // beside the first; it waits for that admission to be over and runs every step
    // again, the lookup first, so it joins what the first was admitted as.
    let (mut d, fake) = daemon();
    let t = unindexed(&d, &fake);
    d.start().unwrap();
    for c in ["hang-headers", "hang"] {
        command(&fake, json!({ "do": c }));
    }
    let text = "Ten crates, please.";
    std::thread::scope(|s| {
        let first = s.spawn(reply(&d, &t, text));
        eventually("the first header read", || {
            records(&fake, "headers").len() == 1
        });
        let second = s.spawn(reply(&d, &t, text));
        let behind = within(|| d.log().matches("needs-headers").count() == 2);
        command(&fake, json!({"do": "release-headers", "finished": true}));
        let joined = within(|| d.log().contains("op=1 joined"));
        command(&fake, json!({"do": "release", "outcome": "accepted"}));
        let answers = (first.join().unwrap(), second.join().unwrap());
        assert!(behind && joined, "behind {behind}, joined {joined}");
        assert_eq!(answers, (accepted(), accepted()));
    });
    assert_eq!(fake.submissions().unwrap(), 1);
    assert_eq!(records(&fake, "headers").len(), 1, "the second read none");
}

#[test]
fn a_header_read_that_does_not_finish_looks_up_again_and_joins_what_was_admitted_meanwhile() {
    // §AR-networks.4: a fetch that does not finish runs every step again, the lookup
    // first, so a request identical to one admitted meanwhile joins it. A read filled
    // the index during the fetch, so the second needed no headers and waited for none.
    let (mut d, fake) = daemon();
    let t = unindexed(&d, &fake);
    d.start().unwrap();
    for c in ["hang-headers", "hang"] {
        command(&fake, json!({ "do": c }));
    }
    let text = "Ten crates, please.";
    std::thread::scope(|s| {
        let first = s.spawn(reply(&d, &t, text));
        eventually("the first header read", || {
            records(&fake, "headers").len() == 1
        });
        let mut store = akoe_store::Store::open(&d.store_path("mail-me")).unwrap();
        let tx = store.begin().unwrap();
        tx.put_mail_row(&index_row(O1, 1, at("2026-12-01T09:00:00Z")))
            .unwrap();
        tx.commit().unwrap();
        drop(store);
        let second = s.spawn(reply(&d, &t, text));
        let sent = within(|| fake.submissions().unwrap() == 1);
        command(&fake, json!({"do": "release-headers", "finished": false}));
        let joined = within(|| d.log().contains("op=1 joined"));
        command(&fake, json!({"do": "release", "outcome": "accepted"}));
        let answers = (first.join().unwrap(), second.join().unwrap());
        assert!(sent && joined, "sent {sent}, joined {joined}");
        assert_eq!(answers, (accepted(), accepted()), "never nothing sent");
    });
    assert_eq!(fake.submissions().unwrap(), 1);
    assert_eq!(records(&fake, "headers").len(), 1, "the second read none");
}

#[test]
fn a_header_read_that_does_not_finish_is_refused_as_a_step_now_refuses_it() {
    // §AR-networks.4: one a step refuses once its fetch did not finish is refused as that
    // step says, not cannot-vouch; another reply accepted during the fetch made it stale.
    let (mut d, fake) = daemon();
    let t = unindexed(&d, &fake);
    d.start().unwrap();
    command(&fake, json!({"do": "hang-headers"}));
    std::thread::scope(|s| {
        let first = s.spawn(reply(&d, &t, "Ten crates, please."));
        eventually("the first header read", || {
            records(&fake, "headers").len() == 1
        });
        let other = s.spawn(reply(&d, &t, "Twelve crates, please."));
        let answered = within(|| other.is_finished());
        command(&fake, json!({"do": "release-headers", "finished": false}));
        let answers = (first.join().unwrap(), other.join().unwrap());
        assert!(
            answered,
            "the other reply waited for this one's header read"
        );
        let stale = json!({"status": "refused", "note": "mail-me: stale: operation 1 was \
            accepted: \"Twelve crates, please.\"; nothing sent"});
        assert_eq!(answers, ((0, stale), accepted()));
    });
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn a_reply_identical_to_one_still_reading_headers_is_never_told_nothing_was_sent() {
    // §AR-networks.4: the second waits behind the first's header read; that read does not
    // finish, and with the second still to read the first is `unavailable`, never nothing
    // sent, as the second is then sent: exit 1, not a defect's 70 (§AR-forge.3).
    let (mut d, fake) = daemon();
    let t = unindexed(&d, &fake);
    d.start().unwrap();
    for c in ["hang-headers", "hang-headers", "hang"] {
        command(&fake, json!({ "do": c }));
    }
    let text = "Ten crates, please.";
    std::thread::scope(|s| {
        let first = s.spawn(reply(&d, &t, text));
        eventually("the first header read", || {
            records(&fake, "headers").len() == 1
        });
        let second = s.spawn(reply(&d, &t, text));
        let behind = within(|| d.log().matches("needs-headers").count() == 2);
        command(&fake, json!({"do": "release-headers", "finished": false}));
        let first = first.join().unwrap();
        command(&fake, json!({"do": "release-headers", "finished": true}));
        let sent = within(|| fake.submissions().unwrap() == 1);
        command(&fake, json!({"do": "release", "outcome": "accepted"}));
        let second = second.join().unwrap();
        assert!(behind && sent, "behind {behind}, sent {sent}");
        let unavailable = json!({"stdout": "", "stderr": "mail-me: cannot vouch: the newest \
            message's headers were not read, and an identical request reads them now; ask \
            again\n"});
        assert_eq!(first, (1, unavailable), "ephor keeps the send pending");
        assert_eq!(second, accepted());
    });
    assert_eq!(fake.submissions().unwrap(), 1);
}
