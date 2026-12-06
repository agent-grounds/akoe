//! The attempt, bracketed by its two transactions on the actor (§AR-ledger.3,
//! §AR-overview.4.2).
//!
//! The mark is committed on the actor; the one submission runs on a task the
//! actor spawns, with a shared handle on the sender, so the account's reads go
//! on and a client killed at its timeout never ends the attempt; the outcome
//! comes back to the actor and is recorded in one transaction with the
//! generation it advances, and every request waiting on it is answered. On a
//! stream, the accepted message is cut as the read path cuts the stream
//! ([`crate::read::cutting`]). Each kill point is reached on the way
//! (§AR-testing.5).
//!
//! An operation the store holds in flight is always one this daemon is
//! finishing: an outcome whose record did not commit is held and recorded
//! again, when an identical request joins it, on each follow-up pass and as
//! the actor stops, since the record is no submission; and one no attempt will finish, as
//! after a mark that did not commit, is settled as recovery settles it
//! (§AR-ledger.4), so no request waits on an attempt nothing runs and no
//! conversation stays blocked by one.

use akoe_ledger::{Account, KillPoint, KillSwitch, LedgerError, LedgerStore, LedgerTx};
use akoe_model::{OperationNumber, OperationState, Outcome};
use akoe_net::Sender;
use akoe_net::send::Attempt;
use akoe_rpc::RpcError;
use tokio::sync::oneshot;

use crate::actor::AccountCtx;
use crate::ledger_store::Cutting;
use crate::log::Line;

use super::follow_up;
use super::state::{Reply, Unrecorded, Waiter};

/// The diagnosis of an `admitted` operation settled because its mark did not
/// commit, so nothing attempted it.
pub(crate) const MARK_NOT_RECORDED: &str = "not attempted: its mark was not recorded";

/// The diagnosis of an `attempting` operation settled with no outcome to
/// record: its bytes may have reached the network.
pub(crate) const OUTCOME_NOT_RECORDED: &str = "its outcome was not recorded";

/// What a request identical to an operation in flight comes to.
pub(crate) enum Joined {
    /// It waits on the receiver it brought.
    Waiting,
    /// The operation was settled; admission runs again.
    Settled,
    /// Nothing finishes the operation, and it could not be settled.
    Failed(RpcError),
}

/// The sender an attempt runs on: a shared handle, or the sender itself, lent
/// out until the outcome comes back (§AR-ledger.3.1).
struct OnLoan {
    sender: Box<dyn Sender>,
    lent: bool,
}

/// Marks admitted operation `number` `attempting`, commits, and starts its one
/// attempt off the actor; the receiver gets the outcome once it is recorded.
pub(crate) fn start(
    ctx: &mut AccountCtx,
    account: Account,
    number: OperationNumber,
) -> oneshot::Receiver<Reply> {
    let (tx, rx) = oneshot::channel();
    reach(ctx, KillPoint::AfterAdmit);
    let now = ctx.now();
    let frozen = match akoe_ledger::mark(&mut ctx.ledger(None), number, now) {
        Ok(f) => f,
        Err(e) => {
            // Nothing will attempt it: settled now rather than left in flight.
            let _ = settle(ctx, number);
            let _ = tx.send(Err(RpcError::internal(format!(
                "operation {number} could not be marked attempting: {e}"
            ))));
            return rx;
        }
    };
    reach(ctx, KillPoint::AfterMark);
    ctx.send.joiners.join(number, Waiter { tx, joined: false });
    let (Some(handle), Some(loan)) = (ctx.handle(), lend(ctx)) else {
        // Nothing was submitted, so it is recorded rejected, not attempted.
        let why = "not attempted: no sender to attempt it".to_owned();
        record(ctx, &account, number, &Attempt::Rejected { why }, None);
        return rx;
    };
    ctx.send.running.insert(number);
    let mut kill = ctx.kill;
    tokio::spawn(async move {
        let OnLoan { mut sender, lent } = loan;
        let attempt = sender.attempt(&frozen).await;
        let _ = kill.reached(KillPoint::AfterSubmit);
        let back = lent.then_some(sender);
        let _ = handle
            .run(move |ctx| record(ctx, &account, number, &attempt, back))
            .await;
    });
    rx
}

/// The sender for one attempt: shared where the adapter can share it, else
/// taken out, which holds new admissions until it is back.
fn lend(ctx: &mut AccountCtx) -> Option<OnLoan> {
    if let Some(sender) = ctx.adapters.sender.as_ref()?.share() {
        return Some(OnLoan {
            sender,
            lent: false,
        });
    }
    let sender = ctx.adapters.sender.take()?;
    ctx.send.lent.get_or_insert_with(Vec::new);
    Some(OnLoan { sender, lent: true })
}

/// Records the attempt's outcome on the actor, answers every waiter, and runs
/// the follow-ups an acceptance owes (§AR-ledger.3). An outcome whose record
/// the store failed is held to be recorded again; one the ledger refuses
/// leaves the operation settled as recovery would settle it.
fn record(
    ctx: &mut AccountCtx,
    account: &Account,
    number: OperationNumber,
    attempt: &Attempt,
    back: Option<Box<dyn Sender>>,
) {
    if let Some(sender) = back {
        ctx.adapters.sender = Some(sender);
        ctx.send.returned();
    }
    ctx.send.running.remove(&number);
    let now = ctx.now();
    let mut kill = ctx.kill;
    let cutting = (attempt.outcome() == Outcome::Accepted && account.on_stream())
        .then(|| cutting(ctx, number))
        .flatten();
    let written = akoe_ledger::record_with(
        &mut ctx.ledger(cutting),
        account,
        number,
        attempt,
        now,
        &mut kill,
    );
    let reply: Reply = match written {
        Ok(answer) => {
            ctx.send.unrecorded.remove(&number);
            Ok(answer)
        }
        Err(e) => {
            Line::new("outcome not recorded")
                .account(ctx.name())
                .op(number)
                .error();
            if matches!(e, LedgerError::Store(_)) {
                let held = Unrecorded {
                    account: account.clone(),
                    attempt: attempt.clone(),
                };
                ctx.send.unrecorded.insert(number, held);
            } else {
                ctx.send.unrecorded.remove(&number);
                let _ = settle(ctx, number);
            }
            Err(RpcError::internal(format!(
                "operation {number}'s outcome was not recorded: {e}"
            )))
        }
    };
    ctx.send.answer(number, &reply);
    if reply.is_ok() && attempt.outcome() == Outcome::Accepted {
        follow_up::soon(ctx);
    }
}

/// A request identical to operation `number`, which the store holds in
/// flight, waits for its outcome as `waiter` (§AR-ledger.2 step 1): on the
/// attempt this daemon runs, or on the held outcome, recorded again now. With
/// neither, nothing will finish the operation, so it is settled as recovery
/// settles it and admission runs again (§AR-ledger.4).
pub(crate) fn join(ctx: &mut AccountCtx, number: OperationNumber, waiter: Waiter) -> Joined {
    if ctx.send.running.contains(&number) {
        ctx.send.joiners.join(number, waiter);
        return Joined::Waiting;
    }
    if let Some(held) = ctx.send.unrecorded.get(&number).cloned() {
        ctx.send.joiners.join(number, waiter);
        record(ctx, &held.account, number, &held.attempt, None);
        return Joined::Waiting;
    }
    match settle(ctx, number) {
        Ok(()) => Joined::Settled,
        Err(e) => Joined::Failed(e),
    }
}

/// Records again every outcome whose record did not commit; each follow-up
/// pass begins with it, and the actor ends with it as it stops
/// (§AR-ledger.3.1).
pub(crate) fn record_unrecorded(ctx: &mut AccountCtx) {
    let held: Vec<_> = std::mem::take(&mut ctx.send.unrecorded)
        .into_iter()
        .collect();
    for (number, u) in held {
        record(ctx, &u.account, number, &u.attempt, None);
    }
}

/// Settles operation `number`, which no attempt of this daemon will finish,
/// as recovery after a crash settles one (§AR-ledger.4), and resubmits
/// nothing: `admitted` becomes `rejected`, not attempted; `attempting`
/// becomes `unknown`, since its bytes may have reached the network. Any other
/// state is left as it is.
fn settle(ctx: &mut AccountCtx, number: OperationNumber) -> Result<(), RpcError> {
    let now = ctx.now();
    let settled = (|| -> Result<Option<OperationState>, LedgerError> {
        let mut db = ctx.ledger(None);
        let mut tx = db.begin()?;
        let Some(mut op) = tx.operation(number)? else {
            return Ok(None);
        };
        let Some((state, _)) = op.state.recovered() else {
            return Ok(None);
        };
        op.diagnosis = Some(
            match op.state {
                OperationState::Admitted => MARK_NOT_RECORDED,
                _ => OUTCOME_NOT_RECORDED,
            }
            .to_owned(),
        );
        op.state = state;
        op.outcome_at = Some(now);
        tx.update_operation(&op)?;
        tx.commit()?;
        Ok(Some(state))
    })();
    match settled {
        Ok(None) => Ok(()),
        Ok(Some(state)) => {
            Line::new("settled")
                .account(ctx.name())
                .op(number)
                .outcome(match state {
                    OperationState::Unknown => "unknown",
                    _ => "rejected",
                })
                .warn();
            Ok(())
        }
        Err(e) => {
            Line::new("not settled")
                .account(ctx.name())
                .op(number)
                .error();
            Err(RpcError::internal(format!(
                "operation {number} is in flight with no attempt, and could not be settled: {e}"
            )))
        }
    }
}

/// How Akoe's own message is cut where operation `number` went into a
/// stream: as the read path cuts the stream now (§AR-ledger.3). None where the
/// store cannot say, and the message then joins no unit.
fn cutting(ctx: &mut AccountCtx, number: OperationNumber) -> Option<Cutting> {
    let conversation = ctx.store.read().ok()?.operation(number).ok()??.conversation;
    crate::read::cutting(ctx, conversation).ok()?
}

/// Reaches `point`; a fault-injection build dies there (§AR-testing.5).
fn reach(ctx: &mut AccountCtx, point: KillPoint) {
    let _ = ctx.kill.reached(point);
}
