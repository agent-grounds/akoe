//! Admission's first step, the lookup: it reads only the ledger, needs no
//! lease, runs on a restored account too, and comes before every refusal
//! (§AR-ledger.2 step 1, §FS-sending.5.1).
//!
//! A reply is found by its descriptor's generation, on the counter the
//! descriptor was issued on, and its trimmed text: an operation of the
//! descriptor's conversation, or of another key of its merge set only from the
//! merge's generation on, since before it the two counted apart
//! (§AR-store.2); on a stream the conversation is the whole stream, so a
//! descriptor an older unit carried still finds what was admitted through it.
//! A send is found by its caller key, whose newest operation is the one found
//! (§AR-store.3).

use akoe_model::diagnosis::Refusal;
use akoe_model::operation::LookupVerdict;
use akoe_model::payload::{Identity, Payload, PayloadPart, SendPayload};
use akoe_model::{CallerKey, ConversationKey, Generation, OperationKind};

use crate::answer::answer_for;
use crate::error::LedgerError;
use crate::record::OperationRecord;
use crate::request::{Admission, Refused};
use crate::store::{ConversationRow, LedgerTx};

/// Where the lookup leaves a request.
pub(crate) enum Lookup {
    /// Answered, joined or refused: admission ends here.
    Done(Admission),
    /// A new operation; for a send whose key's newest operation was a
    /// definite failure, that operation's conversation, which a new mail tried
    /// again goes into.
    GoOn(Option<ConversationKey>),
}

/// The lookup of a reply (§AR-ledger.2 step 1).
pub(crate) fn reply<T: LedgerTx>(
    tx: &mut T,
    on_stream: bool,
    conversation: Option<&ConversationRow>,
    generation: Generation,
    identity: &Identity,
) -> Result<Lookup, LedgerError> {
    let Some(conversation) = conversation else {
        return Ok(Lookup::GoOn(None));
    };
    let hash = identity.hash();
    let found = tx
        .operations_at(conversation.key, generation)?
        .into_iter()
        .filter(|op| op.kind == OperationKind::Reply && op.identity == hash)
        .max_by_key(|op| op.number);
    match found {
        Some(op) => verdict(tx, on_stream, op),
        None => Ok(Lookup::GoOn(None)),
    }
}

/// The lookup of a send by its caller key: the same payload is answered as
/// recorded, and another payload is refused, naming the part that differs
/// (§FS-sending.7).
pub(crate) fn send<T: LedgerTx>(
    tx: &mut T,
    on_stream: bool,
    key: &CallerKey,
    payload: &SendPayload,
) -> Result<Lookup, LedgerError> {
    let Some(op) = tx.newest_with_key(key)? else {
        return Ok(Lookup::GoOn(None));
    };
    if op.identity != Identity::send(payload).hash() {
        let differs = match &op.payload {
            Some(Payload::Send(earlier)) => earlier.first_difference(payload),
            _ => None,
        };
        let refusal = Refusal::KeyConflict {
            key: key.clone(),
            operation: op.number,
            differs: differs.unwrap_or(PayloadPart::Payload),
        };
        return Ok(Lookup::Done(Admission::Refused(Refused::new(
            refusal,
            Some(op.conversation),
        ))));
    }
    verdict(tx, on_stream, op)
}

/// What the found operation's state answers (§AR-ledger.2 step 1).
fn verdict<T: LedgerTx>(
    tx: &mut T,
    on_stream: bool,
    op: OperationRecord,
) -> Result<Lookup, LedgerError> {
    Ok(match op.state.lookup(op.finding()) {
        LookupVerdict::AnswerAccepted
        | LookupVerdict::AnswerFoundSent
        | LookupVerdict::AnswerUnknown => {
            Lookup::Done(Admission::Answered(answer_for(tx, on_stream, &op, false)?))
        }
        LookupVerdict::JoinAttempt => Lookup::Done(Admission::Join(op.number)),
        LookupVerdict::GoOn => Lookup::GoOn(Some(op.conversation)),
    })
}
