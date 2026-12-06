//! A request as admission takes it, and what admission makes of it
//! (§AR-ledger.2, §FS-sending.5).

use akoe_model::diagnosis::Refusal;
use akoe_model::mail::MailHeaders;
use akoe_model::payload::SendPayload;
use akoe_model::{CallerKey, ConversationKey, NativeId, OperationNumber, ProjectName, StreamId};
use akoe_model::{ReplyDescriptor, payload::Identity};

use crate::answer::Answer;
use crate::record::Caller;

/// One request to send (§FS-sending.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The caller's uid, from the socket's peer credentials.
    pub uid: u32,
    /// What was asked.
    pub asked: Asked,
    /// The newest message's headers, which the actor fetched on a connection
    /// of its own after an earlier [`Admission::NeedsHeaders`] for this
    /// request (§AR-networks.4).
    pub headers: Option<MailHeaders>,
}

/// A reply on a descriptor, or a send under a caller key (§AR-ledger.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// `akoe-forge reply`: the descriptor ephor handed back, and the text.
    Reply {
        /// The descriptor, parsed; see [`crate::refusal_of_descriptor`].
        target: ReplyDescriptor,
        /// The text, as ephor sent it.
        text: String,
    },
    /// `akoe send`.
    Send {
        /// `--as`, checked against the account's senders (§FS-sending.8).
        as_project: ProjectName,
        /// The caller key, unique within the account (§FS-sending.7).
        key: CallerKey,
        /// The frozen payload, `--reply-to` included.
        payload: SendPayload,
        /// On a chat network, the contact's or group's stream `--to` names,
        /// which the actor resolves before admission (§FS-sending.7).
        stream: Option<StreamId>,
    },
}

impl Request {
    /// Who asked, as the operation records it: the uid and a send's `--as`.
    pub fn caller(&self) -> Caller {
        Caller {
            uid: self.uid,
            as_project: match &self.asked {
                Asked::Send { as_project, .. } => Some(as_project.clone()),
                Asked::Reply { .. } => None,
            },
        }
    }
}

impl Asked {
    /// The request's identity, which the lookup matches (§AR-ledger.1).
    pub fn identity(&self) -> Identity {
        match self {
            Asked::Reply { text, .. } => Identity::reply(text),
            Asked::Send { payload, .. } => Identity::send(payload),
        }
    }

    /// The descriptor the request is admitted by: a reply's target, or a
    /// send's `--reply-to`.
    pub fn descriptor(&self) -> Option<&ReplyDescriptor> {
        match self {
            Asked::Reply { target, .. } => Some(target),
            Asked::Send { payload, .. } => payload.reply_to.as_ref(),
        }
    }
}

/// What admission made of a request (§AR-ledger.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    /// Answered from the ledger with nothing written: an operation found
    /// `accepted`, found `sent`, or `unknown`; or a restore's hold.
    Answered(Answer),
    /// The same request is admitted and not yet recorded: the request joins
    /// that attempt, waits for its outcome and starts none (§FS-sending.5.1).
    Join(OperationNumber),
    /// Refused, with nothing written.
    Refused(Refused),
    /// The descriptor names no conversation of the account, once no restore
    /// holds it: `not-found` of a conversation (§AR-ledger.2 step 2).
    NoConversation(ConversationKey),
    /// Steps 1 to 7 found nothing to answer or refuse, and the mail index
    /// lacks the newest message's headers: nothing was written. The actor
    /// fetches them on a connection of its own and admits again with
    /// [`Request::headers`]; after a fetch that does not finish it admits
    /// once more without them, the lookup first, and refuses one that comes
    /// here again as `Refusal::HeadersUnread`, nothing admitted
    /// (§AR-networks.4).
    NeedsHeaders(ConversationKey),
    /// Admitted and committed; the attempt comes next (§AR-ledger.3).
    Admitted {
        /// The new operation.
        number: OperationNumber,
        /// The conversation it goes into.
        conversation: ConversationKey,
    },
}

/// A refusal and what the actor may finish after the transaction
/// (§AR-ledger.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The diagnosis.
    pub refusal: Refusal,
    /// The conversation it was refused on, for the log line.
    pub conversation: Option<ConversationKey>,
    /// On mail, the message a stale refusal names, whose words the actor may
    /// read with `BODY.PEEK` to finish the diagnosis (§AR-store.4).
    pub read_words_of: Option<NativeId>,
}

impl Refused {
    /// A refusal with nothing to finish.
    pub fn new(refusal: Refusal, conversation: Option<ConversationKey>) -> Self {
        Self {
            refusal,
            conversation,
            read_words_of: None,
        }
    }
}
