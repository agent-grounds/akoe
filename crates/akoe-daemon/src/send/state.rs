//! What the send path keeps on an account's actor between its visits: the
//! attempts it has running, the outcomes whose record did not commit, the
//! requests waiting on either, the requests reading a newest message's
//! headers off it, the sender while it is lent out, and whether a follow-up
//! pass is running (§AR-ledger.2 step 1, §AR-ledger.3, §AR-ledger.3.1,
//! §AR-networks.4).
//!
//! Only the actor touches it, so none of it needs a lock: a request joins an
//! attempt by adding its waiter here, and the visit that records the outcome
//! takes every waiter and answers each one (§FS-sending.5.1). A request joins
//! only an attempt this daemon runs, or an outcome it holds to record again:
//! the store's `admitted` or `attempting` alone is no attempt to wait on.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use akoe_ledger::{Account, Answer, Asked, Joiners};
use akoe_model::payload::IdentityHash;
use akoe_model::{CallerKey, ConversationKey, Generation, OperationNumber};
use akoe_net::send::Attempt;
use akoe_rpc::RpcError;
use tokio::sync::{oneshot, watch};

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

/// An attempt's outcome whose record did not commit, held to be recorded
/// again: the record is not a submission (§AR-ledger.3).
#[derive(Debug, Clone)]
pub(crate) struct Unrecorded {
    /// The account as the attempt was admitted on.
    pub(crate) account: Account,
    /// How the attempt ended.
    pub(crate) attempt: Attempt,
}

/// What the lookup finds two requests identical by (§AR-ledger.2 step 1): a
/// reply's descriptor and trimmed text, or a send's caller key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Twin {
    /// A reply.
    Reply {
        /// The descriptor's conversation.
        conversation: ConversationKey,
        /// Its generation.
        generation: Generation,
        /// The text's identity.
        identity: IdentityHash,
    },
    /// A send, `--reply-to` or not.
    Send(CallerKey),
}

impl Twin {
    /// What `asked` is identical by.
    pub(crate) fn of(asked: &Asked) -> Self {
        match asked {
            Asked::Reply { target, .. } => Self::Reply {
                conversation: target.conversation,
                generation: target.generation,
                identity: asked.identity().hash(),
            },
            Asked::Send { key, .. } => Self::Send(key.clone()),
        }
    }
}

/// The send path's state on one account's actor.
#[derive(Debug, Default)]
pub struct SendState {
    /// Requests waiting on an attempt in flight, by operation.
    pub(crate) joiners: Joiners<Waiter>,
    /// The operations whose attempt this daemon has running, from the mark's
    /// commit until its outcome comes back to the actor.
    pub(crate) running: BTreeSet<OperationNumber>,
    /// The outcomes whose record did not commit, by operation; each stays
    /// `attempting` in the store until a later record commits.
    pub(crate) unrecorded: BTreeMap<OperationNumber, Unrecorded>,
    /// The requests reading the newest message's headers off the actor, by
    /// what makes a request identical to each: the receiver closes once that
    /// request's admission is over, and an identical request that needs the
    /// headers too waits for that rather than read them beside it
    /// (§AR-networks.4).
    pub(crate) reading: HashMap<Twin, watch::Receiver<()>>,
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
    pub(crate) fn answer(&mut self, number: OperationNumber, reply: &Reply) {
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
