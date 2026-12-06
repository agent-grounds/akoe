//! A mail message gone from the server: never the newest a reply answers, and
//! known gone only from every declared folder, once a read that finished
//! dropped its last row there or a reply's header search found no copy
//! (§AR-networks.4).

use std::collections::BTreeSet;

use akoe_model::mail::MailIndexRow;

use super::common::{inbound, mail_thread, observe, p, store};
use super::newest::{SUPPLIER, a2_in, a2_row, date_of, first, received};
use crate::{NewestMail, Tx};

/// The folders the account's mail scopes read.
const DECLARED: &[&str] = &["INBOX", "Archive", "Sent"];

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
    tx.mark_mail_gone(&a2.native_id, DECLARED).unwrap();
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
    tx.mark_mail_gone(&a2.native_id, DECLARED).unwrap();
    assert!(tx.mail_gone(&a2.native_id).unwrap());
    // The cache deleted, nothing is known gone until a header search finds no copy.
    tx.clear_cache(akoe_model::Network::Mail).unwrap();
    assert_eq!(
        newest(&tx),
        Some(NewestMail::Unindexed(a2.native_id.clone()))
    );
    tx.mark_mail_gone(&a2.native_id, DECLARED).unwrap();
    assert_eq!(
        newest(&tx),
        Some(NewestMail::Unindexed(a1.native_id.clone()))
    );
    // A message never recorded, or one with a row, is never marked.
    let stranger = p("x9@example.com");
    tx.mark_mail_gone(&stranger, DECLARED).unwrap();
    assert!(!tx.mail_gone(&stranger).unwrap());
    tx.put_mail_row(&a1_row).unwrap();
    tx.mark_mail_gone(&a1.native_id, DECLARED).unwrap();
    assert!(!tx.mail_gone(&a1.native_id).unwrap());
    assert_eq!(newest(&tx), a1_newest);
}

#[test]
fn a_row_left_in_a_folder_no_longer_read_keeps_nothing_from_being_gone() {
    // §AR-networks.4: gone means gone from every declared folder, so a row the index still
    // holds of a folder the account stopped reading, which no read lists or drops and no
    // copy speaks from, neither keeps the message from being marked nor outlives the mark;
    // once that folder is read again its row is fetched afresh and unmarks the message.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-12-01T09:00:00Z");
    let m1 = received(
        "a1@supplier.example.org",
        SUPPLIER,
        "2026-12-01T09:00:00Z",
        "2026-12-01T09:00:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&m1)).unwrap();
    let m2 = received(
        "a2@supplier.example.org",
        SUPPLIER,
        "2026-12-01T10:01:00Z",
        "2026-12-01T10:01:00Z",
    );
    observe(&tx, key, Some(unit), &inbound(&m2)).unwrap();
    let mut m1_row = a2_row();
    m1_row.location.uid = 1;
    m1_row.headers.message_id = Some(m1.native_id.clone());
    tx.put_mail_row(&m1_row).unwrap();
    // Filed into Suppliers by a server rule, which the scope then stopped reading.
    tx.put_mail_row(&a2_in("Suppliers", 3)).unwrap();
    // The copy that speaks is one in a folder the reads list (§AR-networks.4.1).
    fn read(rows: &[MailIndexRow]) -> Option<&MailIndexRow> {
        rows.iter()
            .find(|r| DECLARED.contains(&r.location.folder.as_str()))
    }
    let newest = |tx: &Tx<'_>| tx.newest_mail(key, &date_of, &read).unwrap();
    assert_eq!(
        newest(&tx),
        Some(NewestMail::Unindexed(m2.native_id.clone()))
    );
    // A reply's header search over the declared folders found no copy.
    tx.mark_mail_gone(&m2.native_id, DECLARED).unwrap();
    assert!(
        tx.mail_gone(&m2.native_id).unwrap(),
        "gone from every declared folder"
    );
    assert_eq!(
        newest(&tx),
        Some(NewestMail::Headers(m1_row.headers.clone()))
    );
    assert!(
        tx.mail_rows_of(&m2.native_id).unwrap().is_empty(),
        "the undeclared folder's row goes with the mark"
    );
    // Suppliers declared again: its read finds the message there and puts its row anew.
    tx.put_mail_row(&a2_in("Suppliers", 3)).unwrap();
    assert!(!tx.mail_gone(&m2.native_id).unwrap());
}

#[test]
fn a_dropped_row_keeps_its_message_dropped_until_a_mark_settles_it() {
    // §AR-networks.4: the drop is kept with the row's removal, in one write, so a read that
    // does not finish loses no mark; the next read that finishes marks the message gone, or,
    // where it holds a row of it again, leaves it unmarked, and either way settles it. A row
    // dropped for a new UIDVALIDITY drops no message, and a deleted cache keeps no drop.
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
    let dropped = |tx: &Tx<'_>| tx.mail_dropped().unwrap();
    let a2_dropped = BTreeSet::from([a2.native_id.clone()]);
    tx.put_mail_row(&a2_row()).unwrap();
    tx.drop_mail_row(&a2_row().location).unwrap();
    assert_eq!(dropped(&tx), a2_dropped);
    assert!(
        !tx.mail_gone(&a2.native_id).unwrap(),
        "a drop marks nothing"
    );
    // Moved to Archive: the next read that finishes finds it there.
    tx.put_mail_row(&a2_in("Archive", 8)).unwrap();
    tx.mark_mail_gone(&a2.native_id, DECLARED).unwrap();
    assert!(!tx.mail_gone(&a2.native_id).unwrap());
    assert!(dropped(&tx).is_empty(), "settled");
    // Deleted from Archive too: the next read that finishes marks it.
    tx.drop_mail_row(&a2_in("Archive", 8).location).unwrap();
    assert_eq!(dropped(&tx), a2_dropped);
    tx.mark_mail_gone(&a2.native_id, DECLARED).unwrap();
    assert!(tx.mail_gone(&a2.native_id).unwrap());
    assert!(dropped(&tx).is_empty(), "settled");
    tx.put_mail_row(&a2_row()).unwrap();
    tx.drop_stale_mail_rows("INBOX", 9).unwrap();
    assert!(dropped(&tx).is_empty(), "renumbered, not dropped");
    tx.put_mail_row(&a2_in("INBOX", 9)).unwrap();
    tx.drop_mail_row(&a2_in("INBOX", 9).location).unwrap();
    tx.clear_cache(akoe_model::Network::Mail).unwrap();
    assert!(dropped(&tx).is_empty(), "the cache deleted");
}
