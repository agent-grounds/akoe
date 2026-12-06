//! What the person's commands rely on in the ledger's rows on the real store:
//! a thread operation's row records the thread's unit, so a purge finds it
//! and waits for its follow-up (§AR-store.3, §AR-store.5.1); and a restored
//! store holds every new send until a person releases it, while a replay of
//! what the copy holds is still answered (§AR-store.5, §AR-ledger.2).

use akoe_daemon::ledger_store::LedgerDb;
use akoe_ledger::{Clock, follow_up};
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
