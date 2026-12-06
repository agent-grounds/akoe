//! Purge: refused unless the unit is retired, its conversation has no
//! unresolved `unknown` and no frozen bytes it deletes still owe a follow-up;
//! then words, title and frozen bytes go and every hash stays (§AR-store.5).

use akoe_model::message::Attachments;
use akoe_model::unit::{Seal, SealReason};
use akoe_model::{Finding, Generation, Outcome, UnitKind};
use sha2::{Digest, Sha256};

use super::common::{
    advance, at, inbound, mail_thread, msg, observe, reply, reply_hash, store, stream,
};
use crate::{FollowUpKind, NewUnit, PurgeRefusal, StoreError};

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
    assert_eq!(o.identity_hash, reply_hash("Deal"));
    let found = tx
        .find_reply(chat, Generation(2), &reply_hash("Deal"))
        .unwrap();
    assert_eq!(
        found.unwrap().number,
        op,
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
