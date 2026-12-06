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

use akoe_ledger::{Account, KillPoint, KillSwitch};
use akoe_model::{OperationNumber, Outcome};
use akoe_net::Sender;
use akoe_net::send::Attempt;
use akoe_rpc::RpcError;
use tokio::sync::oneshot;

use crate::actor::AccountCtx;
use crate::ledger_store::Cutting;
use crate::log::Line;

use super::follow_up;
use super::state::{Reply, Waiter};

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
            let _ = tx.send(Err(RpcError::internal(format!(
                "operation {number} could not be marked attempting: {e}"
            ))));
            return rx;
        }
    };
    reach(ctx, KillPoint::AfterMark);
    ctx.send.joiners.join(number, Waiter { tx, joined: false });
    let (Some(handle), Some(loan)) = (ctx.handle(), lend(ctx)) else {
        let why = RpcError::internal(format!("operation {number} has no sender to attempt it"));
        ctx.send.answer(number, &Err(why));
        return rx;
    };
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
/// the follow-ups an acceptance owes (§AR-ledger.3).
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
    let now = ctx.now();
    let mut kill = ctx.kill;
    let cutting = (attempt.outcome() == Outcome::Accepted && account.on_stream())
        .then(|| cutting(ctx, number))
        .flatten();
    let reply: Reply = akoe_ledger::record_with(
        &mut ctx.ledger(cutting),
        account,
        number,
        attempt,
        now,
        &mut kill,
    )
    .map_err(|e| {
        Line::new("outcome not recorded")
            .account(ctx.name())
            .op(number)
            .error();
        RpcError::internal(format!(
            "operation {number}'s outcome was not recorded: {e}"
        ))
    });
    ctx.send.answer(number, &reply);
    if attempt.outcome() == Outcome::Accepted {
        follow_up::soon(ctx);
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
