//! The gone mark of a mail message no search finds, which a read that
//! finished listing every declared folder rebuilds: one query on the partial
//! index `observed_unsearchable` finds the recorded messages whose id is a
//! digest or past 7-bit, received and dated in the days the listing covers, that no row
//! in a declared folder locates and no mark says gone (§AR-networks.4,
//! §AR-store.4.1).

use std::collections::BTreeSet;
use std::time::Duration;

use akoe_model::mail::{MailIndexRow, searchable};
use akoe_model::{NativeId, Timestamp};

use super::common::{at, inbound, mail_thread, observe, store};
use super::newest::{SUPPLIER, a2_in, received};
use crate::Tx;
use crate::mail_index::unlocated_sql;

/// The folders the account's mail scopes read.
const DECLARED: &[&str] = &["INBOX", "Archive", "Sent"];

const DIGEST: &str = "akoe-digest:00112233445566778899aabbccddeeff";
const EIGHT_BIT: &str = "<2@m\u{fc}nchen.example.org>";

/// Records each of `ids`, dated `sent` and received at `when`, in one mail
/// thread; their ids.
fn dated(tx: &Tx<'_>, ids: &[(&str, &str, &str)]) -> Vec<NativeId> {
    let (key, unit) = mail_thread(tx, "2026-11-01T09:00:00Z");
    ids.iter()
        .map(|(native, sent, when)| {
            let m = received(native, SUPPLIER, sent, when);
            observe(tx, key, Some(unit), &inbound(&m)).unwrap();
            m.native_id
        })
        .collect()
}

/// Records each of `ids`, received at `when`, dated a minute before, in one
/// mail thread; their ids.
fn recorded(tx: &Tx<'_>, ids: &[(&str, &str)]) -> Vec<NativeId> {
    let sent: Vec<String> = ids
        .iter()
        .map(|(_, when)| Timestamp::new(at(when).get() - Duration::from_secs(60)).to_string())
        .collect();
    let ids: Vec<(&str, &str, &str)> = ids
        .iter()
        .zip(&sent)
        .map(|((native, when), sent)| (*native, sent.as_str(), *when))
        .collect();
    dated(tx, &ids)
}

/// The index row of `id` in `folder`, at `uid`.
fn row_of(id: &NativeId, folder: &str, uid: u32) -> MailIndexRow {
    let mut row = a2_in(folder, 7);
    row.location.uid = uid;
    row.headers.message_id = Some(id.clone());
    row
}

fn set(ids: &[&NativeId]) -> BTreeSet<NativeId> {
    ids.iter().map(|id| (*id).clone()).collect()
}

#[test]
fn the_unlocated_are_the_recorded_ids_no_search_finds_that_no_declared_row_holds() {
    // §AR-networks.4: a read that finished listing every declared folder judges the
    // recorded ids no search finds that the server received, and their senders dated, in the
    // days its listing covers, a day past the start date, and marks those no row there locates; a mark, or
    // a row in a folder the reads list, takes one out, and a deleted cache puts it back.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let ids = recorded(
        &tx,
        &[
            (DIGEST, "2026-11-10T09:00:00Z"),
            (EIGHT_BIT, "2026-11-11T09:00:00Z"),
            ("<3@example.org>", "2026-11-12T09:00:00Z"),
            (
                "akoe-digest:ffeeddccbbaa99887766554433221100",
                "2026-11-05T20:00:00Z",
            ),
        ],
    );
    let [digest, eight, _, early] = [&ids[0], &ids[1], &ids[2], &ids[3]];
    let since = Some(at("2026-11-06T00:00:00Z"));
    let unlocated = |tx: &Tx<'_>| tx.mail_unlocated(DECLARED, since).unwrap();
    assert_eq!(
        unlocated(&tx),
        set(&[digest, eight]),
        "never a searchable id"
    );
    assert_eq!(
        tx.mail_unlocated(DECLARED, None).unwrap(),
        set(&[digest, eight, early]),
        "with no start date, every day is listed"
    );
    // A row in a declared folder locates a message; one in a folder no scope reads does not.
    tx.put_mail_row(&row_of(eight, "Archive", 4)).unwrap();
    tx.put_mail_row(&row_of(digest, "Suppliers", 5)).unwrap();
    assert_eq!(unlocated(&tx), set(&[digest]));
    // Marked, it is judged no more, and the undeclared row goes with the mark.
    tx.mark_mail_gone(digest, DECLARED).unwrap();
    assert!(tx.mail_gone(digest).unwrap());
    assert!(unlocated(&tx).is_empty());
    assert!(tx.mail_rows_of(digest).unwrap().is_empty());
    // Restored: the row a read puts unmarks it, so no mark stands beside a row.
    tx.put_mail_row(&row_of(digest, "INBOX", 6)).unwrap();
    assert!(!tx.mail_gone(digest).unwrap());
    assert!(unlocated(&tx).is_empty());
    // The cache deleted, every row and mark goes, and both are judged again.
    tx.clear_cache(akoe_model::Network::Mail).unwrap();
    assert_eq!(unlocated(&tx), set(&[digest, eight]));
}

#[test]
fn under_a_start_date_the_sweep_judges_only_mail_its_sender_dated_in_the_days_it_covers() {
    // §AR-networks.4: a copy may reach a folder days before the copy the record read, as one
    // a list's moderator held; every copy reaches the server after its sender dated it, so a
    // message is judged only where its `Date` falls in the days the listing covers too, and a
    // mail with no `Date`, which the record dates by the copy it read, is never judged.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let late = "2026-11-10T09:00:00Z";
    let ids = dated(
        &tx,
        &[
            (DIGEST, "2026-11-10T08:59:00Z", late),
            (EIGHT_BIT, "2026-11-03T09:00:00Z", late),
            ("<4@m\u{fc}nchen.example.org>", late, late),
        ],
    );
    let since = Some(at("2026-11-06T00:00:00Z"));
    assert_eq!(tx.mail_unlocated(DECLARED, since).unwrap(), set(&[&ids[0]]));
    let every: BTreeSet<NativeId> = ids.iter().cloned().collect();
    assert_eq!(
        tx.mail_unlocated(DECLARED, None).unwrap(),
        every,
        "with no start date, every copy is listed"
    );
}

#[test]
fn the_sweep_judges_exactly_the_ids_no_search_finds() {
    // §AR-networks.4.1: a digest and an id past 7-bit, U+FFFD among them, and no other,
    // as `searchable` refuses them; the store's expression must agree with it.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let when = "2026-11-10T09:00:00Z";
    let natives = [
        DIGEST,
        EIGHT_BIT,
        "<x\u{fffd}@example.org>",
        "<akoe-digest:1@example.org>",
        "AKOE-DIGEST:00112233445566778899aabbccddeeff",
        "akoe-digest",
        "<a1@supplier.example.org>",
    ];
    let pairs: Vec<(&str, &str)> = natives.iter().map(|n| (*n, when)).collect();
    let ids = recorded(&tx, &pairs);
    let refused: BTreeSet<NativeId> = ids.into_iter().filter(|id| !searchable(id)).collect();
    assert_eq!(refused.len(), 3);
    assert_eq!(tx.mail_unlocated(DECLARED, None).unwrap(), refused);
}

#[test]
fn the_sweep_is_one_query_on_the_partial_index_whatever_the_records_size() {
    // §AR-store.4.1: the sweep walks `observed_unsearchable` from its first day and looks
    // each id up by key, never scanning `observed`, `mail_index` or `mail_gone`, so a
    // 100,000-message account pays for the ids no search finds alone.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    for since in [true, false] {
        let sql = format!(
            "EXPLAIN QUERY PLAN {}",
            unlocated_sql(DECLARED.len(), since)
        );
        let mut st = tx.conn().prepare(&sql).unwrap();
        let mut args: Vec<&dyn rusqlite::ToSql> =
            DECLARED.iter().map(|f| f as &dyn rusqlite::ToSql).collect();
        let first = 0_i64;
        if since {
            args.push(&first);
        }
        let plan: Vec<String> = st
            .query_map(args.as_slice(), |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let walk = if since { "SEARCH" } else { "SCAN" };
        let index = format!("{walk} observed USING COVERING INDEX observed_unsearchable");
        assert!(plan.iter().any(|l| l.starts_with(&index)), "{plan:?}");
        // `m` is `mail_index` and `g` `mail_gone`, each looked up by key.
        let by_id = "SEARCH m USING COVERING INDEX mail_index_message_id (message_id=?";
        assert!(plan.iter().any(|l| l.starts_with(by_id)), "{plan:?}");
        let marked = "SEARCH g USING PRIMARY KEY (native_id=?)";
        assert!(plan.iter().any(|l| l == marked), "{plan:?}");
        let scans = plan.iter().filter(|l| l.starts_with("SCAN")).count();
        assert_eq!(scans, usize::from(!since), "{plan:?}");
    }
}
