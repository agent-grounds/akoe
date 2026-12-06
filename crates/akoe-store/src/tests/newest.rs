//! The message a mail reply answers: the newest of its thread by its place,
//! Akoe's own unshown mail by its `Date`, and the native id of one the mail
//! index lacks, whose headers the actor fetches (§AR-networks.4,
//! §AR-forge.2.1). Of a message held in more than one folder, the headers
//! are the copy's that speaks for it (§AR-networks.4.1).

use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};
use akoe_model::message::ObservedMessage;
use akoe_model::{ConversationKey, OperationNumber, Outcome, Timestamp};

use super::common::{advance, at, inbound, mail_thread, msg, observe, own, p, reply, store};
use crate::{NewestMail, Tx};

/// The supplier.
const SUPPLIER: &str = "orders@supplier.example.org";

/// The index row of the supplier's answer `<a2>` to `<a1>`, Cc Cy.
fn a2_row() -> MailIndexRow {
    MailIndexRow {
        location: MailLocation {
            folder: "INBOX".into(),
            uidvalidity: 7,
            uid: 2,
        },
        headers: MailHeaders {
            message_id: Some(p("a2@supplier.example.org")),
            references: vec![p("a1@supplier.example.org")],
            in_reply_to: vec![p("a1@supplier.example.org")],
            subject: Some("Re: Crates".into()),
            from: vec![SUPPLIER.into()],
            reply_to: Vec::new(),
            to: vec!["owner@example.org".into()],
            cc: vec!["cy@supplier.example.org".into()],
        },
        bcc: Vec::new(),
        date: Some(at("2026-12-01T10:01:00Z")),
        internal_date: at("2026-12-01T10:01:00Z"),
        size: 2048,
        flags: Vec::new(),
        bulk: false,
        list_post: None,
    }
}

/// Admits, freezes and accepts a reply on `key`, rendered as `bytes` with the
/// `Message-ID` `native`, accepted at `accepted`.
fn accepted_reply(
    tx: &Tx<'_>,
    key: ConversationKey,
    bytes: &[u8],
    native: &str,
    accepted: &str,
) -> OperationNumber {
    let n = tx.admit(&reply(key, 1, "Ten crates.", accepted)).unwrap();
    tx.freeze(n, bytes, Some(&p(native))).unwrap();
    tx.mark_attempting(n, at(accepted)).unwrap();
    let g = advance(tx, key);
    tx.record_outcome(n, Outcome::Accepted, None, None, at(accepted), g)
        .unwrap();
    n
}

/// A message from `author`, sent at `sent`, that its server received at
/// `received`.
fn received(native: &str, author: &str, sent: &str, received: &str) -> ObservedMessage {
    ObservedMessage {
        received_at: Some(at(received)),
        ..msg(native, author, sent)
    }
}

/// The copy that speaks for a message: the first of its rows, as the mail
/// index lists them.
fn first(rows: &[MailIndexRow]) -> Option<&MailIndexRow> {
    rows.first()
}

/// The `Date` the test's frozen bytes carry, as the mail adapter would read it.
fn date_of(frozen: &[u8]) -> Option<Timestamp> {
    String::from_utf8_lossy(frozen)
        .contains("Date: Tue, 01 Dec 2026 10:00:00 +0000")
        .then(|| at("2026-12-01T10:00:00Z"))
}

const REPLY: &[u8] = b"From: owner@example.org\r\nTo: orders@supplier.example.org\r\n\
    Date: Tue, 01 Dec 2026 10:00:00 +0000\r\nMessage-ID: <akoe.1.ab@example.org>\r\n\
    In-Reply-To: <a1@supplier.example.org>\r\n\r\nTen crates.";

#[test]
fn the_newest_mail_goes_by_place_and_names_the_message_the_index_lacks() {
    // §AR-networks.4: where the index lacks the newest message's row, its id, by the
    // place §AR-forge.2.1 gives it: Akoe's late-filed copy by its Date, not the
    // INTERNALDATE the filing stamped, so the supplier's later answer is the newest.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-12-01T09:00:00Z");
    let a1 = received(
        "a1@supplier.example.org",
        SUPPLIER,
        "2026-12-01T09:00:00Z",
        "2026-12-01T09:00:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&a1)).unwrap();
    accepted_reply(
        &tx,
        key,
        REPLY,
        "akoe.1.ab@example.org",
        "2026-12-01T10:00:00Z",
    );
    let a2 = received(
        "a2@supplier.example.org",
        SUPPLIER,
        "2026-12-01T10:01:00Z",
        "2026-12-01T10:01:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&a2)).unwrap();
    let copy = received(
        "akoe.1.ab@example.org",
        "owner@example.org",
        "2026-12-01T10:00:00Z",
        "2026-12-01T10:02:00Z",
    );
    let rec = observe(&tx, key, Some(unit), &own(&copy)).unwrap();
    assert!(rec.operation.is_some(), "the copy is Akoe's own");
    let last = tx.messages_of(key).unwrap().pop().unwrap();
    assert_eq!(last.native_id, copy.native_id, "last by INTERNALDATE");
    assert_eq!(
        tx.newest_mail(key, &date_of, &first).unwrap(),
        Some(NewestMail::Unindexed(a2.native_id.clone()))
    );
    let indexed = a2_row();
    tx.put_mail_row(&indexed).unwrap();
    assert_eq!(
        tx.newest_mail(key, &date_of, &first).unwrap(),
        Some(NewestMail::Headers(indexed.headers))
    );
}

#[test]
fn an_unshown_reply_is_placed_by_its_date_and_else_by_its_acceptance() {
    // §AR-forge.2.1: Akoe's own mail no read has shown is placed by its Date, "where the
    // frozen bytes carry no readable Date, its acceptance time stands in".
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-12-01T09:00:00Z");
    let a1 = received(
        "a1@supplier.example.org",
        SUPPLIER,
        "2026-12-01T09:00:00Z",
        "2026-12-01T09:00:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&a1)).unwrap();
    // Dated 10:00, accepted only at 10:05, after the supplier's answer reached the server.
    accepted_reply(
        &tx,
        key,
        REPLY,
        "akoe.1.ab@example.org",
        "2026-12-01T10:05:00Z",
    );
    let a2 = received(
        "a2@supplier.example.org",
        SUPPLIER,
        "2026-12-01T10:01:00Z",
        "2026-12-01T10:01:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&a2)).unwrap();
    let indexed = a2_row();
    tx.put_mail_row(&indexed).unwrap();
    assert_eq!(
        tx.newest_mail(key, &date_of, &first).unwrap(),
        Some(NewestMail::Headers(indexed.headers.clone())),
        "by its Date the reply comes before the answer"
    );
    let Some(NewestMail::Headers(own)) = tx.newest_mail(key, &|_| None, &first).unwrap() else {
        panic!("no headers");
    };
    assert_eq!(
        own.message_id,
        Some(p("<akoe.1.ab@example.org>")),
        "with no Date, its acceptance at 10:05 places it last"
    );
}

/// `a2_row` at `folder` under `uidvalidity`, UID 2.
fn a2_in(folder: &str, uidvalidity: u32) -> MailIndexRow {
    let mut row = a2_row();
    row.location = MailLocation {
        folder: folder.into(),
        uidvalidity,
        uid: 2,
    };
    row
}

#[test]
fn a_message_gone_from_every_folder_is_never_the_newest() {
    // §AR-networks.4: a message gone from the server leaves the answer, so a reply answers
    // the newest still there; a dropped row marks nothing until a read that finished marks
    // what has no row left; a row dropped for a new UIDVALIDITY, or a deleted cache,
    // proves nothing gone, and a header search that finds no copy does.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-12-01T09:00:00Z");
    let a1 = received(
        "a1@supplier.example.org",
        SUPPLIER,
        "2026-12-01T09:00:00Z",
        "2026-12-01T09:00:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&a1)).unwrap();
    let a2 = received(
        "a2@supplier.example.org",
        SUPPLIER,
        "2026-12-01T10:01:00Z",
        "2026-12-01T10:01:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&a2)).unwrap();
    let mut a1_row = a2_row();
    a1_row.location.uid = 1;
    a1_row.headers.message_id = Some(a1.native_id.clone());
    a1_row.headers.subject = Some("Crates".into());
    let newest = |tx: &Tx<'_>| tx.newest_mail(key, &date_of, &first).unwrap();
    let a1_newest = Some(NewestMail::Headers(a1_row.headers.clone()));
    let a2_newest = Some(NewestMail::Headers(a2_row().headers));
    tx.put_mail_row(&a1_row).unwrap();
    tx.put_mail_row(&a2_row()).unwrap();
    assert_eq!(newest(&tx), a2_newest);
    // Archived on the phone: a read drops the INBOX row before it lists Archive, so a
    // read cut there has a2 in no row, and still not gone.
    tx.drop_mail_row(&a2_row().location).unwrap();
    assert!(!tx.mail_gone(&a2.native_id).unwrap());
    assert_eq!(
        newest(&tx),
        Some(NewestMail::Unindexed(a2.native_id.clone()))
    );
    tx.put_mail_row(&a2_in("Archive", 8)).unwrap();
    assert_eq!(newest(&tx), a2_newest);
    // A read that finished drops its last row, then marks it.
    tx.drop_mail_row(&a2_in("Archive", 8).location).unwrap();
    tx.mark_mail_gone(&a2.native_id).unwrap();
    assert!(tx.mail_gone(&a2.native_id).unwrap());
    assert_eq!(newest(&tx), a1_newest, "gone from every folder");
    // It comes back: a row is put for it again.
    tx.put_mail_row(&a2_row()).unwrap();
    assert!(!tx.mail_gone(&a2.native_id).unwrap());
    assert_eq!(newest(&tx), a2_newest);
    // INBOX's UIDVALIDITY moved: its rows go, and nothing is known gone.
    tx.drop_stale_mail_rows("INBOX", 9).unwrap();
    assert_eq!(
        newest(&tx),
        Some(NewestMail::Unindexed(a2.native_id.clone()))
    );
    tx.put_mail_row(&a2_in("INBOX", 9)).unwrap();
    tx.drop_mail_row(&a2_in("INBOX", 9).location).unwrap();
    tx.mark_mail_gone(&a2.native_id).unwrap();
    assert!(tx.mail_gone(&a2.native_id).unwrap());
    // The cache deleted, nothing is known gone until a header search finds no copy.
    tx.clear_cache(akoe_model::Network::Mail).unwrap();
    assert_eq!(
        newest(&tx),
        Some(NewestMail::Unindexed(a2.native_id.clone()))
    );
    tx.mark_mail_gone(&a2.native_id).unwrap();
    assert_eq!(
        newest(&tx),
        Some(NewestMail::Unindexed(a1.native_id.clone()))
    );
    // A message never recorded, or one with a row, is never marked.
    let stranger = p("x9@example.com");
    tx.mark_mail_gone(&stranger).unwrap();
    assert!(!tx.mail_gone(&stranger).unwrap());
    tx.put_mail_row(&a1_row).unwrap();
    tx.mark_mail_gone(&a1.native_id).unwrap();
    assert!(!tx.mail_gone(&a1.native_id).unwrap());
    assert_eq!(newest(&tx), a1_newest);
}

#[test]
fn the_newest_mails_headers_are_those_of_the_copy_that_speaks_for_it() {
    // §AR-networks.4.1: a message held twice is reported from one copy, so a reply answers
    // that copy's headers, never another's the index happens to list first; where no
    // copy speaks, as when every row is in a folder no scope reads, the actor fetches.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-12-01T09:00:00Z");
    let a2 = received(
        "a2@supplier.example.org",
        SUPPLIER,
        "2026-12-01T10:01:00Z",
        "2026-12-01T10:01:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&a2)).unwrap();
    let direct = a2_row();
    let mut list = a2_in("Archive", 8);
    list.headers.from = vec!["growers@lists.example.org".into()];
    list.headers.subject = Some("[Growers] Re: Crates".into());
    tx.put_mail_row(&direct).unwrap();
    tx.put_mail_row(&list).unwrap();
    assert_eq!(
        tx.mail_rows_of(&a2.native_id).unwrap()[0],
        list,
        "the index lists Archive first"
    );
    fn inbox(rows: &[MailIndexRow]) -> Option<&MailIndexRow> {
        rows.iter().find(|r| r.location.folder == "INBOX")
    }
    assert_eq!(
        tx.newest_mail(key, &date_of, &inbox).unwrap(),
        Some(NewestMail::Headers(direct.headers))
    );
    assert_eq!(
        tx.newest_mail(key, &date_of, &|_| None).unwrap(),
        Some(NewestMail::Unindexed(a2.native_id.clone()))
    );
}
