//! Gaps and troubles, and what `attention` lists from them: an acknowledged
//! gap is never deleted, and its receipt is listed only for the period the
//! person chose (§AR-store.2, §AR-rpc.2.4).

use akoe_model::{GapId, Interval, Outcome};

use super::common::{at, mail_thread, reply, store};
use crate::{StoreError, TroubleKind};

#[test]
fn an_acknowledged_gap_stays_and_its_receipt_ends() {
    // §AR-store.2: never deleted; the receipt period bounds only the mention.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let lost = Interval {
        from: at("2026-11-01T08:00:00Z"),
        to: at("2026-11-02T08:00:00Z"),
    };
    let g = tx.add_gap(lost, at("2026-11-03T08:00:00Z")).unwrap();
    let a = tx.attention(at("2026-11-03T09:00:00Z")).unwrap();
    assert_eq!(a.gaps.len(), 1);
    assert_eq!(a.changed_at, Some(at("2026-11-03T08:00:00Z")));
    tx.ack_gap(g, 1000, at("2026-11-04T08:00:00Z"), Some(7))
        .unwrap();
    let again = tx.ack_gap(g, 1000, at("2026-11-04T08:00:00Z"), None);
    assert!(matches!(again, Err(StoreError::Conflict(_))));
    let missing = tx.ack_gap(GapId(9), 1000, at("2026-11-04T08:00:00Z"), None);
    assert!(matches!(missing, Err(StoreError::NotFound(_))));

    let a = tx.attention(at("2026-11-05T08:00:00Z")).unwrap();
    assert!(a.gaps.is_empty());
    assert_eq!(a.receipts.len(), 1);
    assert_eq!(
        a.receipts[0].receipt_until,
        Some(at("2026-11-11T08:00:00Z"))
    );
    assert_eq!(a.changed_at, Some(at("2026-11-04T08:00:00Z")));
    let later = tx.attention(at("2026-11-12T08:00:00Z")).unwrap();
    assert!(later.receipts.is_empty());
    assert_eq!(later.changed_at, Some(at("2026-11-11T08:00:00Z")));
    let kept = tx.gaps().unwrap();
    assert_eq!(
        kept[0].acknowledged,
        Some((1000, at("2026-11-04T08:00:00Z")))
    );
}

#[test]
fn a_receipt_that_ends_past_any_time_is_refused_and_nothing_is_acknowledged() {
    // §AR-store.2: the receipt's end is a time the record can hold; one past it is refused.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let lost = Interval {
        from: at("2026-11-01T08:00:00Z"),
        to: at("2026-11-02T08:00:00Z"),
    };
    let g = tx.add_gap(lost, at("2026-11-03T08:00:00Z")).unwrap();
    let e = tx.ack_gap(g, 1000, at("2026-11-04T08:00:00Z"), Some(u32::MAX));
    assert!(matches!(e, Err(StoreError::Conflict(_))), "{e:?}");
    assert_eq!(tx.gap(g).unwrap().unwrap().acknowledged, None);
}

#[test]
fn a_trouble_opens_once_and_clears() {
    // §AR-store.2: a trouble's kind, when it was found and when it cleared.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    assert!(
        tx.raise_trouble(TroubleKind::Expiring, at("2026-11-01T08:00:00Z"))
            .unwrap()
    );
    assert!(
        !tx.raise_trouble(TroubleKind::Expiring, at("2026-11-02T08:00:00Z"))
            .unwrap()
    );
    let a = tx.attention(at("2026-11-02T09:00:00Z")).unwrap();
    assert_eq!(a.troubles.len(), 1);
    assert_eq!(a.troubles[0].found_at, at("2026-11-01T08:00:00Z"));
    assert!(
        tx.clear_trouble(TroubleKind::Expiring, at("2026-11-03T08:00:00Z"))
            .unwrap()
    );
    assert!(
        !tx.clear_trouble(TroubleKind::Expiring, at("2026-11-03T08:00:00Z"))
            .unwrap()
    );
    assert!(
        tx.raise_trouble(TroubleKind::Expiring, at("2026-11-04T08:00:00Z"))
            .unwrap()
    );
    let all = tx.troubles().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].cleared_at, Some(at("2026-11-03T08:00:00Z")));
    let a = tx.attention(at("2026-11-04T09:00:00Z")).unwrap();
    assert_eq!(a.changed_at, Some(at("2026-11-04T08:00:00Z")));
}

#[test]
fn an_unresolved_unknown_is_listed_until_a_finding() {
    // §AR-store.3: attention reads the operation, its unit and its origin.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let mut r = reply(key, 0, "ok", "2026-11-01T09:00:00Z");
    r.unit = Some(unit);
    let n = tx.admit(&r).unwrap();
    tx.mark_attempting(n, at("2026-11-01T09:00:01Z")).unwrap();
    tx.record_outcome(
        n,
        Outcome::Unknown,
        None,
        None,
        at("2026-11-01T09:00:30Z"),
        None,
    )
    .unwrap();
    let a = tx.attention(at("2026-11-01T10:00:00Z")).unwrap();
    assert_eq!(a.operations.len(), 1);
    assert_eq!(
        (a.operations[0].unit, a.operations[0].uid),
        (Some(unit), 1000)
    );
    assert_eq!(a.changed_at, Some(at("2026-11-01T09:00:30Z")));
    tx.resolve(
        n,
        akoe_model::Finding::NotSent,
        1000,
        None,
        at("2026-11-01T11:00:00Z"),
        None,
    )
    .unwrap();
    let a = tx.attention(at("2026-11-01T12:00:00Z")).unwrap();
    assert!(a.operations.is_empty());
    assert_eq!(a.changed_at, Some(at("2026-11-01T11:00:00Z")));
}
