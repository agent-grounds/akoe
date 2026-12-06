//! A crash's leftovers on the SQLite store: what was in flight is settled
//! before the sockets open and nothing is resubmitted, and a person's finding
//! is recorded beside the outcome (§AR-ledger.4, §AR-ledger.6).

use std::ops::ControlFlow;

use akoe_ledger::{Clock, KillPoint, KillSwitch, LedgerError, recover, resolve};
use akoe_model::operation::{STOPPED_BEFORE_ATTEMPT, STOPPED_DURING_ATTEMPT};
use akoe_model::{Finding, Generation, OperationNumber, OperationState};

use crate::{Harness, refused, send};

/// Stops the work at one point, as a `SIGKILL` there would.
struct KillAt(KillPoint);

impl KillSwitch for KillAt {
    fn reached(&mut self, at: KillPoint) -> ControlFlow<()> {
        if at == self.0 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

/// One operation killed after its admission and one after its mark:
/// recovery makes the first `rejected` and the second `unknown`, each with its
/// diagnosis, and submits neither; the `unknown` blocks a new request on its
/// thread until a person finds it `sent`, which advances the thread once
/// (§AR-ledger.4, §AR-ledger.6).
#[tokio::test]
async fn recovery_settles_what_was_in_flight_and_a_finding_unblocks() {
    let mut h = Harness::mail();
    let admitted = h
        .press_with(
            &send("order-12", "Ten crates."),
            &mut KillAt(KillPoint::AfterAdmit),
        )
        .await;
    assert!(matches!(
        admitted,
        Err(LedgerError::Killed(KillPoint::AfterAdmit))
    ));
    let marked = h
        .press_with(
            &send("order-13", "Two crates."),
            &mut KillAt(KillPoint::AfterMark),
        )
        .await;
    assert!(matches!(
        marked,
        Err(LedgerError::Killed(KillPoint::AfterMark))
    ));

    let now = h.clock.now();
    let recovered = recover(&mut h.db(), now).unwrap();
    assert_eq!(recovered.rejected, [OperationNumber(1)]);
    assert_eq!(recovered.unknown, [OperationNumber(2)]);
    assert!(h.net.submissions().is_empty());
    let (thread, generation) = {
        let tx = h.store.read().unwrap();
        let one = tx.operation(OperationNumber(1)).unwrap().unwrap();
        assert_eq!(one.state, OperationState::Rejected);
        assert_eq!(one.diagnosis.as_deref(), Some(STOPPED_BEFORE_ATTEMPT));
        let two = tx.operation(OperationNumber(2)).unwrap().unwrap();
        assert_eq!(two.state, OperationState::Unknown);
        assert_eq!(two.diagnosis.as_deref(), Some(STOPPED_DURING_ATTEMPT));
        (two.conversation, tx.generation(two.conversation).unwrap())
    };
    assert_eq!(generation, Generation::ZERO);
    assert!(
        h.store
            .read()
            .unwrap()
            .in_flight_operations()
            .unwrap()
            .is_empty()
    );

    let mut follow = crate::reply(&h, thread, 0, "Did my order arrive?");
    assert!(refused(h.press(&follow).await).starts_with("blocked: operation 2"));

    let now = h.clock.now();
    let found = resolve(&mut h.db(), OperationNumber(2), Finding::Sent, 1000, now).unwrap();
    assert!(found.recorded_now);
    assert_eq!(h.generation(thread), Generation(1));
    let again = resolve(&mut h.db(), OperationNumber(2), Finding::Sent, 1000, now).unwrap();
    assert!(!again.recorded_now);
    assert_eq!(h.generation(thread), Generation(1));
    {
        let tx = h.store.read().unwrap();
        let two = tx.operation(OperationNumber(2)).unwrap().unwrap();
        assert_eq!(two.state, OperationState::Unknown);
        assert_eq!(two.found(), Some(Finding::Sent));
        assert_eq!(two.advanced, Some(Generation(1)));
    }

    // No read has shown the found message, so the actor fetched its headers.
    follow = crate::reply(&h, thread, 1, "Did my order arrive?");
    follow.headers = Some(akoe_model::mail::MailHeaders {
        message_id: Some(crate::id("<fake.2.2@example.org>")),
        to: vec!["orders@supplier.example.org".into()],
        ..Default::default()
    });
    let answer = crate::answered(h.press(&follow).await);
    assert_eq!(answer.operation, Some(OperationNumber(3)));
    assert_eq!(h.net.submissions().len(), 1);
}
