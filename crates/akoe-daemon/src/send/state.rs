//! What the send path keeps on an account's actor between its visits: the
//! requests waiting on an attempt in flight, the sender while it is lent out,
//! and whether a follow-up pass is running (§AR-ledger.2 step 1,
//! §AR-ledger.3, §AR-ledger.3.1).
//!
//! Only the actor touches it, so none of it needs a lock: a request joins an
//! attempt by adding its waiter here, and the visit that records the outcome
//! takes every waiter and answers each one (§FS-sending.5.1).

use akoe_ledger::{Answer, Joiners};
use akoe_rpc::RpcError;
use tokio::sync::oneshot;

/// What a request is finally told: an answer, or an error the client prints.
pub(crate) type Reply = Result<Answer, RpcError>;

/// One request waiting on an attempt's outcome.
#[derive(Debug)]
pub(crate) struct Waiter {
    /// Where its answer goes; a client that went away is simply not told.
    pub(crate) tx: oneshot::Sender<Reply>,
    /// Whether it joined an attempt another request started, so it is told
    /// nothing was attempted for it (§FS-sending.5.1).
    pub(crate) joined: bool,
}

/// The send path's state on one account's actor.
#[derive(Debug, Default)]
pub struct SendState {
    /// Requests waiting on an attempt in flight, by operation.
    pub(crate) joiners: Joiners<Waiter>,
    /// While a sender that cannot be shared is out on an attempt, the
    /// admissions waiting for it to come back (§AR-ledger.3.1).
    pub(crate) lent: Option<Vec<oneshot::Sender<()>>>,
    /// Whether a follow-up pass is running, so two never try one follow-up
    /// at once (§AR-ledger.3).
    pub(crate) following: bool,
    /// Whether follow-ups were owed while a pass ran, so it goes round again.
    pub(crate) again: bool,
}

impl SendState {
    /// Answers every request waiting on `number` with `reply`; a joiner is
    /// told the attempt was not its own.
    pub(crate) fn answer(&mut self, number: akoe_model::OperationNumber, reply: &Reply) {
        for w in self.joiners.take(number) {
            let mut r = reply.clone();
            if let (Ok(a), true) = (&mut r, w.joined) {
                a.attempted_now = false;
            }
            let _ = w.tx.send(r);
        }
    }

    /// The sender is back: every admission that waited for it goes on.
    pub(crate) fn returned(&mut self) {
        for w in self.lent.take().unwrap_or_default() {
            let _ = w.send(());
        }
    }
}
