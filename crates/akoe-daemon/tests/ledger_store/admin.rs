//! What the person's commands rely on in the ledger's rows on the real store:
//! a thread operation's row records the thread's unit, so a purge finds it
//! and waits for its attempt and its follow-up (§AR-store.3, §AR-store.5.1); and a restored
//! store holds every new send until a person releases it, while a replay of
//! what the copy holds is still answered (§AR-store.5, §AR-ledger.2).

use akoe_daemon::ledger_store::LedgerDb;
use akoe_ledger::{Admission, Clock, admit, follow_up, mark, record};
use akoe_model::{OperationNumber, Outcome};
use akoe_store::{PurgeRefusal, Store, StoreError};

use crate::{Harness, answered, send};

/// The mail is accepted and owes a Sent filing: a purge of its retired
/// thread refuses until the filing is done, then deletes its bytes.
#[tokio::test]
async fn a_thread_operation_keeps_its_unit_so_a_purge_finds_it() {
    let mut h = Harness::mail();
    answered(h.press(&send("order-12", "Ten crates, please.")).await);
    let n = OperationNumber(1);
    let unit = {
        let tx = h.store.read().unwrap();
        let op = tx.operation(n).unwrap().unwrap();
        let unit = tx.newest_unit(op.conversation).unwrap();
        assert!(unit.is_some());
        assert_eq!(op.unit, unit, "every rewrite keeps the thread's unit");
        unit.unwrap()
    };
    let now = h.clock.now();
    let tx = h.store.begin().unwrap();
    tx.retire_unit(unit, 1000, now).unwrap();
    match tx.purge_unit(unit, now) {
        Err(StoreError::PurgeRefused(PurgeRefusal::FollowUpPending(m))) => assert_eq!(m, n),
        other => panic!("purged while the Sent filing is owed: {other:?}"),
    }
    tx.commit().unwrap();
    let sender = h.set.sender.as_deref_mut().unwrap();
    let mut db = LedgerDb::new(&mut h.store, &h.clock, h.side.clone());
    follow_up::pass(&mut db, sender, &h.clock).await.unwrap();
    let tx = h.store.begin().unwrap();
    assert_eq!(tx.purge_unit(unit, now).unwrap().operations, vec![n]);
    let op = tx.operation(n).unwrap().unwrap();
    assert!(op.payload.is_none() && op.frozen.is_none());
}

/// The attempt runs off the actor, so a person's retire and purge can land
/// between its Mark and its Record: the purge waits for the outcome, and the
/// Sent filing the acceptance owes still has the bytes it submits.
#[tokio::test]
async fn a_purge_between_the_mark_and_the_record_waits_for_the_attempt() {
    let mut h = Harness::mail();
    let account = h.account.clone();
    let now = h.clock.now();
    let request = send("order-12", "Ten crates, please.");
    let mut db = LedgerDb::new(&mut h.store, &h.clock, h.side.clone());
    let sender = h.set.sender.as_deref_mut().unwrap();
    let Admission::Admitted { number, .. } =
        admit(&mut db, &account, Some(&*sender), &request, now).unwrap()
    else {
        panic!("not admitted");
    };
    let frozen = mark(&mut db, number, now).unwrap();
    drop(db);
    let tx = h.store.begin().unwrap();
    let unit = tx.operation(number).unwrap().unwrap().unit.unwrap();
    tx.retire_unit(unit, 1000, now).unwrap();
    match tx.purge_unit(unit, now) {
        Err(StoreError::PurgeRefused(PurgeRefusal::InFlight(m))) => assert_eq!(m, number),
        other => panic!("purged while the attempt was in flight: {other:?}"),
    }
    tx.commit().unwrap();
    let attempt = sender.attempt(&frozen).await;
    let mut db = LedgerDb::new(&mut h.store, &h.clock, h.side.clone());
    let answer = record(&mut db, &account, number, &attempt, now).unwrap();
    assert_eq!(answer.outcome, Outcome::Accepted);
    let pending = follow_up::pending(&mut db).unwrap();
    assert_eq!(pending.len(), 1, "the Sent filing has its bytes");
    assert_eq!(pending[0].follow_up.frozen, frozen);
}

/// A copy taken after one mail and restored: a new mail is held `unknown`
/// with no operation, the copy's mail is still answered from the record, and
/// after the release a new mail is sent.
#[tokio::test]
async fn a_restored_store_holds_what_is_new_until_released() {
    let mut h = Harness::mail();
    let first = send("order-12", "Ten crates, please.");
    answered(h.press(&first).await);
    let copies = tempfile::tempdir().unwrap();
    let copy = copies.path().join("mail-me").join("store.sqlite");
    let now = h.clock.now();
    h.store.backup_to(&copy, now).unwrap();
    let path = h.store.path().to_owned();
    h.store = Store::restore(&copy, &path, h.clock.now()).unwrap();
    let held = answered(h.press(&send("order-13", "Five crates more.")).await);
    assert_eq!((held.outcome, held.operation), (Outcome::Unknown, None));
    let again = answered(h.press(&first).await);
    assert_eq!(
        (again.outcome, again.operation),
        (Outcome::Accepted, Some(OperationNumber(1)))
    );
    assert_eq!(h.net.submissions().len(), 1, "nothing new went out");
    let tx = h.store.begin().unwrap();
    assert!(tx.release_restore(h.clock.now()).unwrap());
    tx.commit().unwrap();
    let sent = answered(h.press(&send("order-13", "Five crates more.")).await);
    assert_eq!(sent.outcome, Outcome::Accepted);
    assert_eq!(h.net.submissions().len(), 2);
}
