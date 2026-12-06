//! Admission: one transaction in the account's actor, testing in order —
//! lookup, restored, vouch, blocked, stale, used generation, allowed and
//! quota — and admitting only once every test has passed (§AR-ledger.2,
//! §FS-sending.5). The insert is held to the quota again before the commit,
//! since it grows the record (§AR-store.5.1).
//!
//! The lookup comes before every refusal, so a request the ledger already
//! holds is answered as recorded whatever would refuse a new one. A refusal
//! writes nothing: its transaction is dropped uncommitted. Because the actor
//! handles one request at a time, two identical requests arriving together are
//! admitted once, and the second joins the first's attempt.

use akoe_model::diagnosis::Refusal;
use akoe_model::payload::Identity;
use akoe_model::{
    ConversationId, ConversationKey, DESCRIPTOR_VERSION, DescriptorError, Generation,
    OperationState, ReplyDescriptor, StreamId, Timestamp,
};
use akoe_net::Sender;

use crate::account::Account;
use crate::answer::Answer;
use crate::error::LedgerError;
use crate::lookup::{self, Lookup};
use crate::record::OperationRecord;
use crate::request::{Admission, Asked, Refused, Request};
use crate::store::{ConversationRow, LedgerStore, LedgerTx};

#[path = "admit_new.rs"]
mod admit_new;

/// The refusal a reply target that is no descriptor of this Akoe's gets: one
/// of another version is refused, nothing sent; one that is not a descriptor
/// at all is a malformed request, which has none (§AR-forge.3).
pub fn refusal_of_descriptor(e: &DescriptorError) -> Option<Refusal> {
    match e {
        DescriptorError::UnknownVersion(v) => Some(Refusal::UnknownVersion(*v)),
        DescriptorError::Malformed(_) => None,
    }
}

/// Admits `request` in one transaction, committed only when it admits
/// (§AR-ledger.2). `sender` renders the frozen bytes at step 8; an account
/// without one cannot send.
pub fn admit<S: LedgerStore>(
    store: &mut S,
    account: &Account,
    sender: Option<&dyn Sender>,
    request: &Request,
    now: Timestamp,
) -> Result<Admission, LedgerError> {
    let mut tx = store.begin()?;
    let admission = admit_in(&mut tx, account, sender, request, now)?;
    if matches!(admission, Admission::Admitted { .. }) {
        tx.commit()?;
    }
    log(account, &admission);
    Ok(admission)
}

/// Where a request goes, once the lookup found nothing to answer.
pub(crate) struct Destination {
    /// The conversation; none for a new mail, or a stream Akoe lacks yet.
    pub conversation: Option<ConversationRow>,
    /// The descriptor's generation, for a reply or a `--reply-to` send.
    pub generation: Option<Generation>,
    /// A chat send's stream.
    pub stream: Option<StreamId>,
}

fn admit_in<T: LedgerTx>(
    tx: &mut T,
    account: &Account,
    sender: Option<&dyn Sender>,
    request: &Request,
    now: Timestamp,
) -> Result<Admission, LedgerError> {
    let on_stream = account.on_stream();
    let identity = request.asked.identity();
    let destination = match &request.asked {
        Asked::Reply { target, .. } => {
            // A reply's destination is its descriptor, so one this account
            // never issued has nothing to look up (§AR-forge.4).
            if let Some(refused) = foreign(account, target) {
                return Ok(refused);
            }
            let conversation = tx.conversation(target.conversation)?;
            let found = lookup::reply(
                tx,
                on_stream,
                conversation.as_ref(),
                target.generation,
                &identity,
            )?;
            if let Lookup::Done(admission) = found {
                return Ok(admission);
            }
            if let Some(held) = held(tx, account, conversation.as_ref())? {
                return Ok(held);
            }
            let Some(conversation) = conversation else {
                return Ok(Admission::NoConversation(target.conversation));
            };
            Destination {
                conversation: Some(conversation),
                generation: Some(target.generation),
                stream: None,
            }
        }
        Asked::Send {
            key,
            payload,
            stream,
            ..
        } => {
            let prior = match lookup::send(tx, on_stream, key, payload)? {
                Lookup::Done(admission) => return Ok(admission),
                Lookup::GoOn(prior) => prior,
            };
            match send_destination(tx, account, payload.reply_to.as_ref(), stream, prior)? {
                Ok(destination) => destination,
                Err(admission) => return Ok(admission),
            }
        }
    };
    if let Some(refused) = gates(
        tx,
        account,
        sender.is_some(),
        request,
        &destination,
        &identity,
    )? {
        return Ok(Admission::Refused(refused));
    }
    let sender = sender.ok_or_else(|| LedgerError::Inconsistent("no sender".to_owned()))?;
    admit_new::admit_new(tx, account, sender, request, destination, &identity, now)
}

/// A send's destination after its key's lookup: a `--reply-to` conversation,
/// a chat stream, the conversation a retried key's first operation created,
/// or a new mail's, created at step 8 (§AR-ledger.1).
fn send_destination<T: LedgerTx>(
    tx: &mut T,
    account: &Account,
    reply_to: Option<&ReplyDescriptor>,
    stream: &Option<StreamId>,
    prior: Option<ConversationKey>,
) -> Result<Result<Destination, Admission>, LedgerError> {
    if let Some(target) = reply_to {
        let conversation = tx.conversation(target.conversation)?;
        if let Some(held) = held(tx, account, conversation.as_ref())? {
            return Ok(Err(held));
        }
        if let Some(refused) = foreign(account, target) {
            return Ok(Err(refused));
        }
        let Some(conversation) = conversation else {
            return Ok(Err(Admission::NoConversation(target.conversation)));
        };
        return Ok(Ok(Destination {
            conversation: Some(conversation),
            generation: Some(target.generation),
            stream: None,
        }));
    }
    let known = match (&prior, stream) {
        (Some(key), _) => Some(*key),
        (None, Some(stream)) if account.on_stream() => tx.find_stream(stream)?,
        _ => None,
    };
    let conversation =
        match known {
            Some(key) => Some(tx.conversation(key)?.ok_or_else(|| {
                LedgerError::Inconsistent(format!("conversation {key} has no row"))
            })?),
            None => None,
        };
    if let Some(held) = held(tx, account, conversation.as_ref())? {
        return Ok(Err(held));
    }
    if account.on_stream() && conversation.is_none() && stream.is_none() {
        return Err(LedgerError::Inconsistent(
            "a chat send names no contact's or group's stream".to_owned(),
        ));
    }
    Ok(Ok(Destination {
        conversation,
        generation: None,
        stream: stream.clone().filter(|_| account.on_stream()),
    }))
}

/// A descriptor of a version this Akoe does not know, or of another account
/// (§AR-forge.4).
fn foreign(account: &Account, target: &ReplyDescriptor) -> Option<Admission> {
    let refusal = if target.akoe != DESCRIPTOR_VERSION {
        Refusal::UnknownVersion(target.akoe)
    } else if target.account != account.uuid {
        Refusal::OtherAccount
    } else {
        return None;
    };
    Some(Admission::Refused(Refused::new(refusal, None)))
}

/// Step 2: a restored account no person has released answers anything new
/// `unknown`, naming the copy, and writes nothing (§FS-record.2.3).
fn held<T: LedgerTx>(
    tx: &mut T,
    account: &Account,
    conversation: Option<&ConversationRow>,
) -> Result<Option<Admission>, LedgerError> {
    Ok(tx.restored_hold()?.map(|copy| {
        let id: Option<ConversationId> = conversation.map(|c| c.reported.clone());
        Admission::Answered(Answer::held(&account.name, copy, id))
    }))
}

/// Steps 3 to 7, in order (§AR-ledger.2).
fn gates<T: LedgerTx>(
    tx: &mut T,
    account: &Account,
    has_sender: bool,
    request: &Request,
    destination: &Destination,
    identity: &Identity,
) -> Result<Option<Refused>, LedgerError> {
    let key = destination.conversation.as_ref().map(|c| c.key);
    let refuse = |refusal| Ok(Some(Refused::new(refusal, key)));
    if account.cannot_vouch() {
        return refuse(Refusal::CannotVouchNewest);
    }
    if let Some(conversation) = &destination.conversation {
        // Step 4: on a stream every unit shares the stream's operations.
        let blocking = tx
            .operations_on(&conversation.set)?
            .into_iter()
            .filter(OperationRecord::blocks)
            .min_by_key(|op| op.number);
        if let Some(op) = blocking {
            return refuse(Refusal::Blocked {
                operation: op.number,
                attempting: op.state != OperationState::Unknown,
            });
        }
        if let Some(generation) = destination.generation {
            if generation < conversation.generation {
                let (cause, read) = crate::stale::cause(tx, conversation, generation)?;
                return Ok(Some(Refused {
                    refusal: Refusal::Stale(cause),
                    conversation: key,
                    read_words_of: read,
                }));
            }
            let hash = identity.hash();
            let used = tx
                .operations_at(&conversation.set, generation)?
                .into_iter()
                .filter(|op| op.uses_generation() && op.identity != hash)
                .min_by_key(|op| op.number);
            if let Some(op) = used {
                return refuse(Refusal::UsedGeneration {
                    operation: op.number,
                    generation,
                });
            }
        }
    }
    if let Some(refusal) = not_allowed(account, has_sender, &request.asked) {
        return refuse(refusal);
    }
    if let Some(quota) = account.quota
        && tx.record_bytes()? >= quota
    {
        return refuse(Refusal::QuotaFull { bytes: quota });
    }
    Ok(None)
}

/// Step 7: whether the account may send this at all (§FS-sending.8).
fn not_allowed(account: &Account, has_sender: bool, asked: &Asked) -> Option<Refusal> {
    if !account.facts.can_send || !has_sender {
        return Some(Refusal::CannotSend);
    }
    match asked {
        Asked::Reply { .. } if !account.replies => Some(Refusal::RepliesOff),
        Asked::Reply { .. } => None,
        Asked::Send { as_project, .. } if !account.senders.contains(as_project) => {
            Some(Refusal::SenderNotAllowed(as_project.clone()))
        }
        Asked::Send { payload, .. } if account.on_stream() && payload.subject.is_some() => {
            Some(Refusal::SubjectOnChat)
        }
        Asked::Send { .. } => None,
    }
}

/// One log line per admission, with no content (§AR-overview.6).
fn log(account: &Account, admission: &Admission) {
    let dash = |n: Option<u64>| n.map_or_else(|| "-".to_owned(), |n| n.to_string());
    let conv = |k: Option<ConversationKey>| dash(k.map(ConversationKey::get));
    match admission {
        Admission::Refused(r) => tracing::info!(
            "{} conv={} op={} refused={}",
            account.name,
            conv(r.conversation),
            dash(r.refusal.operation().map(|n| n.get())),
            r.refusal.word()
        ),
        Admission::Admitted {
            number,
            conversation,
        } => tracing::info!(
            "{} conv={} op={number} admitted",
            account.name,
            conversation.get()
        ),
        Admission::Answered(a) => tracing::info!(
            "{} op={} answered={}",
            account.name,
            dash(a.operation.map(|n| n.get())),
            a.outcome
        ),
        Admission::Join(number) => tracing::info!("{} op={number} joined", account.name),
        Admission::NoConversation(key) => {
            tracing::info!("{} conv={} not-found", account.name, key.get())
        }
        Admission::NeedsHeaders(key) => {
            tracing::info!("{} conv={} needs-headers", account.name, key.get())
        }
    }
}
