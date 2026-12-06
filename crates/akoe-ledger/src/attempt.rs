//! The attempt, bracketed by two transactions: mark it `attempting` and
//! commit, hand the frozen bytes to the sender once, then record the outcome
//! in one transaction (§AR-ledger.3, §FS-sending.2).
//!
//! Nothing here retries: the sender makes one submission and classifies it,
//! and the ledger records what it said. The actor may run [`mark`] and
//! [`record`] itself around a sender it moved into a task, so reads go on while
//! the attempt is in flight; [`attempt`] runs the three steps in place. The
//! kill points of §AR-testing.5 are reached through a [`KillSwitch`].

use std::ops::ControlFlow;

use akoe_model::{OperationNumber, OperationState, Timestamp};
use akoe_net::Sender;
use akoe_net::send::{Attempt, Frozen};

use crate::account::Account;
use crate::admission::admit;
use crate::answer::{Answer, answer_for};
use crate::error::LedgerError;
use crate::request::{Admission, Request};
use crate::store::{LedgerStore, LedgerTx};

#[path = "attempt_record.rs"]
mod outcome;

/// The points a fault-injecting `akoed` can be killed at, as a `SIGKILL`
/// would (§AR-testing.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KillPoint {
    /// The operation is admitted and committed; it was never marked.
    AfterAdmit,
    /// The mark is committed; nothing was submitted.
    AfterMark,
    /// The sender submitted; its answer was not recorded.
    AfterSubmit,
    /// The outcome is written in its transaction, which never commits.
    BeforeOutcomeCommit,
}

impl KillPoint {
    /// Every point, in the order an attempt reaches them.
    pub const ALL: [KillPoint; 4] = [
        KillPoint::AfterAdmit,
        KillPoint::AfterMark,
        KillPoint::AfterSubmit,
        KillPoint::BeforeOutcomeCommit,
    ];

    /// Its name in `AKOE_KILL_AT`.
    pub fn name(self) -> &'static str {
        match self {
            KillPoint::AfterAdmit => "after-admit",
            KillPoint::AfterMark => "after-mark",
            KillPoint::AfterSubmit => "after-submit",
            KillPoint::BeforeOutcomeCommit => "before-outcome-commit",
        }
    }

    /// The point `AKOE_KILL_AT` names, if it is one of the ledger's.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// Told at each kill point; `Break` stops the work there and nothing after it
/// is committed (§AR-testing.5). A fault-injecting `akoed` aborts instead.
pub trait KillSwitch: Send {
    /// The attempt reached `at`.
    fn reached(&mut self, at: KillPoint) -> ControlFlow<()>;
}

/// The switch of every build without fault injection: it never stops.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoKill;

impl KillSwitch for NoKill {
    fn reached(&mut self, _at: KillPoint) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }
}

/// The time each state is stamped with; the ledger keeps no clock.
pub trait Clock: Send + Sync {
    /// Now.
    fn now(&self) -> Timestamp;
}

fn stop(kill: &mut dyn KillSwitch, at: KillPoint) -> Result<(), LedgerError> {
    match kill.reached(at) {
        ControlFlow::Continue(()) => Ok(()),
        ControlFlow::Break(()) => Err(LedgerError::Killed(at)),
    }
}

/// The mark: sets the operation `attempting` and commits, before anything is
/// submitted, and returns the frozen bytes it was admitted with (§AR-ledger.3).
pub fn mark<S: LedgerStore>(
    store: &mut S,
    number: OperationNumber,
    now: Timestamp,
) -> Result<Frozen, LedgerError> {
    let mut tx = store.begin()?;
    let mut op = tx
        .operation(number)?
        .ok_or(LedgerError::NoOperation(number))?;
    if op.state != OperationState::Admitted || !op.state.can_become(OperationState::Attempting) {
        return Err(LedgerError::WrongState {
            number,
            state: op.state,
            wanted: OperationState::Admitted,
        });
    }
    let frozen = op.frozen().ok_or_else(|| {
        LedgerError::Inconsistent(format!("operation {number} has no frozen bytes"))
    })?;
    op.state = OperationState::Attempting;
    op.attempted_at = Some(now);
    tx.update_operation(&op)?;
    tx.commit()?;
    Ok(frozen)
}

/// The record: writes the outcome, the network's id, and on `accepted` the
/// generation it advances, in one transaction (§AR-ledger.3). Its answer says
/// the attempt was made now.
pub fn record<S: LedgerStore>(
    store: &mut S,
    account: &Account,
    number: OperationNumber,
    attempt: &Attempt,
    now: Timestamp,
) -> Result<Answer, LedgerError> {
    record_with(store, account, number, attempt, now, &mut NoKill)
}

/// The record, as [`record`] writes it, reaching the kill point before its
/// commit through `kill`, for an actor that ran the attempt itself
/// (§AR-ledger.3, §AR-testing.5).
pub fn record_with<S: LedgerStore>(
    store: &mut S,
    account: &Account,
    number: OperationNumber,
    attempt: &Attempt,
    now: Timestamp,
    kill: &mut dyn KillSwitch,
) -> Result<Answer, LedgerError> {
    let mut tx = store.begin()?;
    let op = outcome::write(&mut tx, account, number, attempt, now)?;
    let answer = answer_for(&mut tx, account.on_stream(), &op, true)?;
    stop(kill, KillPoint::BeforeOutcomeCommit)?;
    tx.commit()?;
    tracing::info!(
        "{} conv={} op={number} outcome={}",
        account.name,
        op.conversation.get(),
        attempt.outcome()
    );
    Ok(answer)
}

/// Marks an admitted operation, submits it once and records the outcome
/// (§AR-ledger.3).
pub async fn attempt<S: LedgerStore>(
    store: &mut S,
    account: &Account,
    sender: &mut dyn Sender,
    number: OperationNumber,
    clock: &dyn Clock,
    kill: &mut dyn KillSwitch,
) -> Result<Answer, LedgerError> {
    let frozen = mark(store, number, clock.now())?;
    stop(kill, KillPoint::AfterMark)?;
    let answer = sender.attempt(&frozen).await;
    stop(kill, KillPoint::AfterSubmit)?;
    record_with(store, account, number, &answer, clock.now(), kill)
}

/// Admits a request and, where it is admitted, attempts it at once
/// (§AR-overview.4.2). An admitted request comes back as
/// [`Admission::Answered`] with its outcome; this never returns
/// [`Admission::Admitted`].
pub async fn admit_and_attempt<'s, 'd: 's, S: LedgerStore>(
    store: &mut S,
    account: &Account,
    sender: Option<&'s mut (dyn Sender + 'd)>,
    request: &Request,
    clock: &dyn Clock,
    kill: &mut dyn KillSwitch,
) -> Result<Admission, LedgerError> {
    let Some(sender) = sender else {
        return admit(store, account, None, request, clock.now());
    };
    let admission = admit(store, account, Some(&*sender), request, clock.now())?;
    let Admission::Admitted { number, .. } = admission else {
        return Ok(admission);
    };
    stop(kill, KillPoint::AfterAdmit)?;
    let answer = attempt(store, account, sender, number, clock, kill).await?;
    Ok(Admission::Answered(answer))
}
