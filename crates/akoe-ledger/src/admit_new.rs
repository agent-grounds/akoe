//! Admission's step 8: render the frozen bytes, assign the native id, and
//! insert the operation as `admitted` (§AR-ledger.2 step 8).
//!
//! A new mail creates its conversation in the same transaction, with an issued
//! id, its `thread` unit and the assigned `Message-ID` as an alias, so the Sent
//! read-back and every reply join it; a mail tried again under a key the lookup
//! found `rejected` or found `not-sent` goes into the conversation the key's
//! first operation created, and its own `Message-ID` joins its aliases, as a
//! reply's and a `--reply-to` send's join the conversation they answer, so the
//! Sent read-back joins it though its headers name none of the thread's ids,
//! as when every id the thread holds is 8-bit (§AR-networks.4.1). A chat send
//! creates the contact's or group's stream where Akoe has none.
//!
//! The insert grows the record, and the Admit commit is none of the commits
//! the quota exempts, so a record the inserted operation takes past the quota
//! is refused naming it, the transaction dropped and nothing sent; one left at
//! the quota exactly is admitted (§AR-store.5.1, §FS-record.4.3.1).

use akoe_model::diagnosis::Refusal;
use akoe_model::payload::{Identity, Payload};
use akoe_model::{OperationKind, OperationState, Timestamp};
use akoe_net::Sender;
use akoe_net::send::{Admitted, ReplyContext};

use super::Destination;
use crate::account::Account;
use crate::error::LedgerError;
use crate::record::OperationRecord;
use crate::request::{Admission, Asked, Refused, Request};
use crate::store::LedgerTx;

/// Renders and inserts the operation; every test before it has passed.
pub(super) fn admit_new<T: LedgerTx>(
    tx: &mut T,
    account: &Account,
    sender: &dyn Sender,
    request: &Request,
    destination: Destination,
    identity: &Identity,
    now: Timestamp,
) -> Result<Admission, LedgerError> {
    let context = match context(tx, account, request, &destination)? {
        Ok(context) => context,
        Err(needs) => return Ok(needs),
    };
    let number = tx.next_operation_number()?;
    let (kind, payload, key) = match &request.asked {
        Asked::Reply { text, .. } => (
            OperationKind::Reply,
            Payload::Reply { text: text.clone() },
            None,
        ),
        Asked::Send { key, payload, .. } => (
            OperationKind::Send,
            Payload::Send(payload.clone()),
            Some(key.clone()),
        ),
    };
    let admitted = Admitted {
        number,
        kind,
        payload: payload.clone(),
        from: account.from.clone(),
        owner: account.owner.clone(),
        context,
    };
    let known = destination.conversation.as_ref().map(|c| c.key);
    let frozen = match sender.render(&admitted) {
        Ok(frozen) => frozen,
        Err(refusal) => return Ok(Admission::Refused(Refused::new(refusal, known))),
    };
    let conversation = match (&destination.conversation, &destination.stream) {
        (Some(c), _) => {
            // A reply's id too: its headers may name none of the thread's ids
            // (§AR-ledger.2 step 8).
            if !account.on_stream()
                && let Some(id) = &frozen.native_id
            {
                tx.add_alias(c.key, id)?;
            }
            c.key
        }
        (None, Some(stream)) => tx.create_stream(stream, now)?,
        (None, None) => {
            let id = frozen.native_id.as_ref().ok_or_else(|| {
                LedgerError::Inconsistent("a new mail was rendered with no Message-ID".to_owned())
            })?;
            tx.create_mail_conversation(id, now)?
        }
    };
    let unit = destination.generation.and(
        destination
            .conversation
            .as_ref()
            .and_then(|c| c.newest_unit.clone()),
    );
    let record = OperationRecord {
        number,
        kind,
        state: OperationState::Admitted,
        conversation,
        generation: destination.generation,
        key,
        unit,
        identity: identity.hash(),
        payload: Some(payload),
        frozen: Some(frozen.bytes),
        native_id: frozen.native_id,
        network_id: None,
        caller: request.caller(),
        diagnosis: None,
        resolution: None,
        advanced_to: None,
        admitted_at: now,
        attempted_at: None,
        outcome_at: None,
    };
    tx.insert_operation(&record)?;
    if let Some(quota) = account.quota
        && tx.record_bytes()? > quota
    {
        let refusal = Refusal::QuotaFull { bytes: quota };
        return Ok(Admission::Refused(Refused::new(refusal, known)));
    }
    Ok(Admission::Admitted {
        number,
        conversation,
    })
}

/// What the message is rendered against: a reply's newest message's headers
/// on mail, or its stream on chat; a chat send's stream; nothing for a new
/// mail. A mail reply whose headers the index lacks, and the request did not
/// bring, needs them fetched first (§AR-networks.4).
fn context<T: LedgerTx>(
    tx: &mut T,
    account: &Account,
    request: &Request,
    destination: &Destination,
) -> Result<Result<Option<ReplyContext>, Admission>, LedgerError> {
    let Some(conversation) = &destination.conversation else {
        return Ok(Ok(destination
            .stream
            .clone()
            .map(|stream| ReplyContext::Chat { stream })));
    };
    if destination.generation.is_none() {
        return Ok(Ok(destination
            .stream
            .clone()
            .map(|stream| ReplyContext::Chat { stream })));
    }
    if account.on_stream() {
        let stream = conversation.stream.clone().ok_or_else(|| {
            LedgerError::Inconsistent(format!("conversation {} is no stream", conversation.key))
        })?;
        return Ok(Ok(Some(ReplyContext::Chat { stream })));
    }
    let headers = match tx.newest_headers(&conversation.set)? {
        Some(headers) => headers,
        None => match &request.headers {
            Some(headers) => headers.clone(),
            None => return Ok(Err(Admission::NeedsHeaders(conversation.key))),
        },
    };
    Ok(Ok(Some(ReplyContext::Mail(headers))))
}
