//! Follow-ups: work an accepted operation owes that touches the network again,
//! a Sent filing or a Gmail label, recorded beside it and repeated until it
//! succeeds (§AR-ledger.3, §FS-sending.11).
//!
//! A follow-up never submits the message again: it goes to the sender's
//! `follow_up`, never to `attempt`, and a failed one stays pending for the next
//! pass (§FS-sending.9). A Sent filing whose `APPEND` may have been stored is
//! searched for first by the mail adapter.

use akoe_model::Timestamp;
use akoe_net::Sender;
use akoe_net::send::FollowUp;

use crate::attempt::Clock;
use crate::error::LedgerError;
use crate::store::{FollowUpId, LedgerStore, LedgerTx};

/// A pending follow-up, ready to hand to the sender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    /// Its row.
    pub id: FollowUpId,
    /// What the sender is asked to do, with the operation's frozen bytes.
    pub follow_up: FollowUp,
}

/// What one pass did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pass {
    /// Follow-ups that finished and are done.
    pub done: usize,
    /// Follow-ups that did not finish and stay pending.
    pub pending: usize,
}

/// Every pending follow-up that can be done, oldest first. One whose
/// operation has no frozen bytes left cannot be, and is passed over with a
/// line naming it, so it holds up no other operation's follow-up.
pub fn pending<S: LedgerStore>(store: &mut S) -> Result<Vec<Pending>, LedgerError> {
    let mut tx = store.begin()?;
    let mut out = Vec::new();
    for row in tx.pending_follow_ups()? {
        let op = tx
            .operation(row.operation)?
            .ok_or(LedgerError::NoOperation(row.operation))?;
        let Some(frozen) = op.frozen() else {
            tracing::warn!("op={} owes a follow-up unfrozen; passed over", op.number);
            continue;
        };
        out.push(Pending {
            id: row.id,
            follow_up: FollowUp {
                operation: row.operation,
                kind: row.kind,
                frozen,
            },
        });
    }
    Ok(out)
}

/// Marks a follow-up done, in its own transaction.
pub fn done<S: LedgerStore>(
    store: &mut S,
    id: FollowUpId,
    now: Timestamp,
) -> Result<(), LedgerError> {
    let mut tx = store.begin()?;
    tx.follow_up_done(id, now)?;
    tx.commit()?;
    Ok(())
}

/// Tries every pending follow-up once; what fails stays pending.
pub async fn pass<S: LedgerStore>(
    store: &mut S,
    sender: &mut dyn Sender,
    clock: &dyn Clock,
) -> Result<Pass, LedgerError> {
    let mut pass = Pass::default();
    for p in pending(store)? {
        match sender.follow_up(&p.follow_up).await {
            Ok(()) => {
                done(store, p.id, clock.now())?;
                pass.done += 1;
            }
            Err(_) => {
                tracing::info!("op={} follow-up pending", p.follow_up.operation);
                pass.pending += 1;
            }
        }
    }
    Ok(pass)
}
