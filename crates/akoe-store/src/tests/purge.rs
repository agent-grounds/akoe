//! Purge: refused unless the unit is retired, its conversation has no
//! unresolved `unknown` and no frozen bytes it deletes still owe a follow-up;
//! then words, title and frozen bytes go and every hash stays, and the record
//! the quota measures shrinks by what went, though never by the mail index
//! (§AR-store.5, §AR-store.5.1).

use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};
use akoe_model::message::Attachments;
use akoe_model::unit::{Seal, SealReason};
use akoe_model::{Finding, Generation, NativeId, Outcome, UnitKind};
use sha2::{Digest, Sha256};

use super::common::{
    advance, at, inbound, kept, mail_thread, msg, observe, p, reply, reply_hash, said, store,
    stream,
};
use crate::{FollowUpKind, NewUnit, PurgeRefusal, StoreError, quota_reached};

#[test]
fn a_purge_refuses_then_deletes_words_and_keeps_every_hash() {
    // §AR-store.5: the refusals in order, then what goes and what stays.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "C024BE91L", "2026-11-01T08:00:00Z");
    let unit = NewUnit {
        kind: UnitKind::Episode,
        opened_at: at("2026-11-01T08:00:00Z"),
        scope: None,
        mode: None,
        title: Some("Ana: the offer".into()),
        title_from: None,
    };
    let u1 = tx.open_unit(chat, &unit).unwrap();
    let m = msg("1733.0001", "U0ANA", "2026-11-01T08:00:00Z");
    let rec = observe(&tx, chat, Some(u1), &inbound(&m)).unwrap();
    tx.put_chat_cache(rec.id, Some("the offer is €100"), &Attachments::default())
        .unwrap();
    let edit = akoe_model::message::Revision {
        message: m.native_id.clone(),
        words: Some("the offer is €1,000".into()),
        at: at("2026-11-01T09:00:00Z"),
    };
    tx.record_revision(chat, &edit, false).unwrap();
    tx.put_chat_cache(rec.id, Some("the offer is €1,000"), &Attachments::default())
        .unwrap();

    let mut sent = reply(chat, 2, "Deal", "2026-11-01T10:00:00Z");
    sent.unit = Some(u1);
    let op = tx.admit(&sent).unwrap();
    tx.freeze(op, b"Deal", None).unwrap();
    tx.mark_attempting(op, at("2026-11-01T10:00:01Z")).unwrap();
    tx.record_outcome(
        op,
        Outcome::Unknown,
        None,
        Some("timeout"),
        at("2026-11-01T10:00:30Z"),
        None,
    )
    .unwrap();
    tx.seal_unit(
        u1,
        Seal {
            at: at("2026-11-02T08:00:00Z"),
            reason: SealReason::Closed,
        },
    )
    .unwrap();

    let refused = |e: StoreError| match e {
        StoreError::PurgeRefused(r) => r,
        other => panic!("not a refusal: {other}"),
    };
    let e = tx.purge_unit(u1, at("2026-11-20T08:00:00Z")).err().unwrap();
    assert_eq!(refused(e), PurgeRefusal::NotRetired);
    tx.retire_unit(u1, 1000, at("2026-11-20T08:00:00Z"))
        .unwrap();
    let e = tx.purge_unit(u1, at("2026-11-20T08:00:00Z")).err().unwrap();
    assert_eq!(refused(e), PurgeRefusal::Unknown(op));
    tx.resolve(
        op,
        Finding::Sent,
        1000,
        None,
        at("2026-11-20T08:01:00Z"),
        advance(&tx, chat),
    )
    .unwrap();
    // A finding of `sent` advanced the generation; the unit stays retired.
    assert!(tx.unit_known(u1).unwrap().retired);
    let n2 = tx.admit(&{
        let mut r = reply(chat, 3, "Signed", "2026-11-20T09:00:00Z");
        r.unit = Some(u1);
        r
    });
    let n2 = n2.unwrap();
    tx.freeze(n2, b"Signed", None).unwrap();
    tx.mark_attempting(n2, at("2026-11-20T09:00:01Z")).unwrap();
    tx.record_outcome(
        n2,
        Outcome::Accepted,
        None,
        None,
        at("2026-11-20T09:00:02Z"),
        advance(&tx, chat),
    )
    .unwrap();
    let f = tx.add_follow_up(n2, FollowUpKind::Label, "Deals", at("2026-11-20T09:00:02Z"));
    let f = f.unwrap();
    let e = tx.purge_unit(u1, at("2026-11-21T08:00:00Z")).err().unwrap();
    assert_eq!(
        refused(e).to_string(),
        format!("operation {} still owes a follow-up", n2.0)
    );
    tx.follow_up_done(f, at("2026-11-21T07:00:00Z")).unwrap();

    let purged = tx.purge_unit(u1, at("2026-11-21T08:00:00Z")).unwrap();
    assert_eq!((purged.messages, purged.operations), (1, vec![op, n2]));
    let unit = tx.unit_known(u1).unwrap();
    assert_eq!(
        (unit.title, unit.purged_at),
        (None, Some(at("2026-11-21T08:00:00Z")))
    );
    let m = tx.members(u1).unwrap().remove(0);
    assert_eq!(
        (m.words, m.revision),
        (None, 2),
        "the row and its revision count stay"
    );
    let hash = tx.purged_words_hash(m.id).unwrap().unwrap();
    assert_eq!(
        hash.as_slice(),
        Sha256::digest("the offer is €1,000").as_slice()
    );
    let o = tx.operation_known(op).unwrap();
    assert_eq!((o.payload, o.frozen), (None, None));
    assert_eq!(
        (o.conversation, o.generation, o.identity_hash),
        (chat, Some(Generation(2)), reply_hash("Deal")),
        "an identical request is still found"
    );
}

#[test]
fn a_purge_waits_for_an_operation_still_being_sent() {
    // §AR-store.5: an admitted or attempting operation owes its Sent filing as soon as it is
    // accepted, so a purge waits for its outcome rather than delete the bytes it submits.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let m = msg("a1@example.com", "bo@example.com", "2026-11-01T08:00:00Z");
    observe(&tx, key, Some(unit), &inbound(&m)).unwrap();
    let mut sent = reply(key, 1, "Ten crates", "2026-11-01T09:00:00Z");
    sent.unit = Some(unit);
    let op = tx.admit(&sent).unwrap();
    tx.freeze(op, b"Ten crates", None).unwrap();
    tx.retire_unit(unit, 1000, at("2026-11-01T09:00:00Z"))
        .unwrap();
    let when = at("2026-11-01T09:00:05Z");
    let refused = |e: StoreError| match e {
        StoreError::PurgeRefused(r) => r,
        other => panic!("not a refusal: {other}"),
    };
    let e = tx.purge_unit(unit, when).err().unwrap();
    assert_eq!(refused(e), PurgeRefusal::InFlight(op), "admitted");
    tx.mark_attempting(op, at("2026-11-01T09:00:01Z")).unwrap();
    let e = tx.purge_unit(unit, when).err().unwrap();
    assert_eq!(
        refused(e).to_string(),
        format!("operation {} is being sent; wait for its outcome", op.0)
    );
    assert!(tx.operation_known(op).unwrap().frozen.is_some());
    tx.record_outcome(op, Outcome::Accepted, None, None, when, advance(&tx, key))
        .unwrap();
    assert_eq!(tx.purge_unit(unit, when).unwrap().operations, vec![op]);
}

#[test]
fn a_purge_lowers_the_record_size_a_full_quota_is_measured_by() {
    // §AR-store.5.1: the pages a purge frees no longer count, so purging is a remedy for a
    // full quota; the file reuses them before it grows.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let m = msg("a1@example.com", "bo@example.com", "2026-11-01T08:00:00Z");
    observe(&tx, key, Some(unit), &inbound(&m)).unwrap();
    let text = "Ten crates of seed potatoes. ".repeat(16 * 1024);
    let mut sent = reply(key, 1, &text, "2026-11-01T09:00:00Z");
    sent.unit = Some(unit);
    let op = tx.admit(&sent).unwrap();
    tx.freeze(op, text.as_bytes(), None).unwrap();
    tx.mark_attempting(op, at("2026-11-01T09:00:01Z")).unwrap();
    let when = at("2026-11-01T09:00:02Z");
    tx.record_outcome(op, Outcome::Accepted, None, None, when, advance(&tx, key))
        .unwrap();
    tx.retire_unit(unit, 1000, at("2026-11-02T08:00:00Z"))
        .unwrap();
    tx.commit().unwrap();
    let full = s.record_bytes().unwrap();
    assert!(quota_reached(full, full));

    let tx = s.begin().unwrap();
    tx.purge_unit(unit, at("2026-11-03T08:00:00Z")).unwrap();
    tx.commit().unwrap();
    let purged = s.record_bytes().unwrap();
    let freed = u64::try_from(2 * text.len()).unwrap();
    assert!(
        purged + freed / 2 < full && !quota_reached(purged, full),
        "the record held {full} bytes before the purge and {purged} after"
    );
    // What the purge freed holds the next words, within the quota it had reached.
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-11-04T08:00:00Z");
    let words = "x".repeat(64 * 1024);
    let m = said("m1", "+15550142", "2026-11-04T08:00:00Z", &words);
    observe(&tx, chat, None, &kept(&m)).unwrap();
    tx.commit_within(Some(full)).unwrap();
    assert!(s.record_bytes().unwrap() < full);
}

#[test]
fn a_purge_of_many_ordinary_messages_clears_the_quota_they_filled() {
    // §AR-store.5.1: words of ordinary size free bytes inside pages that stay in use, which
    // lower no page count; the purge compacts the file, so the size falls by what went.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-11-01T08:00:00Z");
    let opened = NewUnit {
        kind: UnitKind::Episode,
        opened_at: at("2026-11-01T08:00:00Z"),
        scope: None,
        mode: None,
        title: None,
        title_from: None,
    };
    let unit = tx.open_unit(chat, &opened).unwrap();
    let words = "Are you coming Sunday? Bring the seed potatoes, ten crates. ".repeat(2);
    let n = 3000;
    for i in 0..n {
        let when = format!(
            "2026-11-01T{:02}:{:02}:{:02}Z",
            8 + i / 3600,
            i / 60 % 60,
            i % 60
        );
        let m = said(&format!("m{i}"), "+15550142", &when, &words);
        observe(&tx, chat, Some(unit), &kept(&m)).unwrap();
    }
    let sealed = Seal {
        at: at("2026-11-02T08:00:00Z"),
        reason: SealReason::Closed,
    };
    tx.seal_unit(unit, sealed).unwrap();
    tx.retire_unit(unit, 1000, at("2026-11-03T08:00:00Z"))
        .unwrap();
    tx.commit().unwrap();
    let full = s.record_bytes().unwrap();
    assert!(quota_reached(full, full));

    let tx = s.begin().unwrap();
    tx.purge_unit(unit, at("2026-11-04T08:00:00Z")).unwrap();
    tx.commit().unwrap();
    s.compact().unwrap();
    let purged = s.record_bytes().unwrap();
    let freed = u64::try_from(n * words.len()).unwrap();
    assert!(
        purged + freed / 2 < full && !quota_reached(purged, full),
        "the record held {full} bytes before {freed} bytes of words were purged, {purged} after"
    );
}

#[test]
fn a_purge_leaves_the_mail_index_the_quota_counts() {
    // §AR-store.5.1: the quota measures the whole file, the mail index included, and a purge
    // deletes no index row, so a quota set near what the index alone takes stays reached.
    let (_dir, mut s) = store();
    let n = 2000_u32;
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    for i in 0..=n {
        let when = format!(
            "2026-11-01T{:02}:{:02}:{:02}Z",
            8 + i / 3600,
            i / 60 % 60,
            i % 60
        );
        let m = msg(&format!("m{i}@example.com"), "bo@example.com", &when);
        observe(&tx, key, Some(unit), &inbound(&m)).unwrap();
    }
    tx.retire_unit(unit, 1000, at("2026-11-02T08:00:00Z"))
        .unwrap();
    tx.commit().unwrap();
    s.compact().unwrap();
    let without = s.record_bytes().unwrap();

    // The index rows of the thread's messages, which a read put beside them.
    let tx = s.begin().unwrap();
    for uid in 1..=n {
        tx.put_mail_row(&index_row(uid)).unwrap();
    }
    tx.commit().unwrap();
    s.compact().unwrap();
    let with = s.record_bytes().unwrap();
    let index = with - without;
    assert!(
        index >= u64::from(n) * 100,
        "{n} index rows take {index} bytes"
    );
    let quota = without + index / 2;
    assert!(quota_reached(with, quota));

    let tx = s.begin().unwrap();
    tx.purge_unit(unit, at("2026-11-03T08:00:00Z")).unwrap();
    tx.commit().unwrap();
    s.compact().unwrap();
    let purged = s.record_bytes().unwrap();
    assert!(
        quota_reached(purged, quota),
        "{purged} bytes after the purge, against a quota of {quota}"
    );
    let rows = s.read().unwrap().mail_rows("INBOX", 7).unwrap().len();
    assert_eq!(rows, usize::try_from(n).unwrap());
}

/// The index row of message `uid` of the long INBOX thread, naming the one
/// before it.
fn index_row(uid: u32) -> MailIndexRow {
    let id = format!("m{uid}@example.com");
    let before = format!("m{}@example.com", uid - 1);
    MailIndexRow {
        location: MailLocation {
            folder: "INBOX".into(),
            uidvalidity: 7,
            uid,
        },
        headers: MailHeaders {
            message_id: Some(p(&id)),
            references: vec![p::<NativeId>("m0@example.com"), p(&before)],
            in_reply_to: vec![p(&before)],
            subject: Some("Re: Order 12".into()),
            from: vec!["bo@example.com".into()],
            reply_to: Vec::new(),
            to: vec!["owner@example.org".into()],
            cc: vec!["sales@example.com".into()],
        },
        bcc: Vec::new(),
        date: Some(at("2026-11-01T08:00:00Z")),
        internal_date: at("2026-11-01T08:00:01Z"),
        size: 2048,
        flags: vec!["\\Seen".into()],
        bulk: false,
        list_post: None,
    }
}
