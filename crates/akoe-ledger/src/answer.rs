//! The answer to a request that was found, held or attempted
//! (§FS-sending.5.1, §FS-sending.10.1, §AR-forge.3).
//!
//! An answer that returns an earlier acceptance says the earlier send was
//! accepted and that nothing was attempted now; the clients word it so
//! (§FS-sending.10.1). An operation a person found `sent` is answered as
//! accepted, saying so.

use akoe_model::diagnosis::UnknownNote;
use akoe_model::{
    AccountName, CalendarDate, ConversationId, Finding, OperationNumber, OperationState, Outcome,
    Timestamp,
};

use crate::record::OperationRecord;

/// What the caller is told (§AR-forge.3, §FS-interfaces.4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The operation; none under a restore's hold, since nothing was
    /// admitted.
    pub operation: Option<OperationNumber>,
    /// `accepted`, `rejected` or `unknown`; `accepted` for an `unknown` a
    /// person found `sent`.
    pub outcome: Outcome,
    /// Whether the acceptance is a person's finding of `sent`.
    pub found_sent: bool,
    /// When the network accepted it, where it did.
    pub accepted_at: Option<Timestamp>,
    /// Whether this request made the attempt, rather than finding it made.
    pub attempted_now: bool,
    /// The conversation it went into; none for a held new mail.
    pub conversation: Option<ConversationId>,
    /// The note an `unknown` or `rejected` answer carries.
    pub note: Option<Note>,
}

/// The note beside an answer that is not an acceptance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// `unknown`: the operation, or a restore's hold (§FS-interfaces.3.2).
    Unknown(UnknownNote),
    /// `rejected`: the network's reason, or why it was never attempted.
    Rejected(String),
}

impl Answer {
    /// The answer an operation's record gives, once it has an outcome.
    /// `None` while it is `admitted` or `attempting`: no answer reports
    /// success before the network's acceptance (§FS-sending.9).
    pub fn of(
        op: &OperationRecord,
        conversation: Option<ConversationId>,
        attempted_now: bool,
    ) -> Option<Self> {
        let outcome = op.state.outcome()?;
        let found_sent = op.state == OperationState::Unknown && op.finding() == Some(Finding::Sent);
        let (outcome, note) = match outcome {
            Outcome::Accepted => (Outcome::Accepted, None),
            Outcome::Unknown if found_sent => (Outcome::Accepted, None),
            Outcome::Unknown => (
                Outcome::Unknown,
                Some(Note::Unknown(UnknownNote::Operation(op.number))),
            ),
            Outcome::Rejected => (
                Outcome::Rejected,
                Some(Note::Rejected(op.diagnosis.clone().unwrap_or_default())),
            ),
        };
        Some(Self {
            operation: Some(op.number),
            outcome,
            found_sent,
            accepted_at: (op.state == OperationState::Accepted)
                .then_some(op.outcome_at)
                .flatten(),
            attempted_now,
            conversation,
            note,
        })
    }

    /// A restore's hold: anything new answers `unknown`, naming the copy,
    /// and nothing is admitted (§AR-ledger.2 step 2, §FS-record.2.3).
    pub fn held(
        account: &AccountName,
        copy: CalendarDate,
        conversation: Option<ConversationId>,
    ) -> Self {
        Self {
            operation: None,
            outcome: Outcome::Unknown,
            found_sent: false,
            accepted_at: None,
            attempted_now: false,
            conversation,
            note: Some(Note::Unknown(UnknownNote::Restored {
                account: account.clone(),
                copy,
            })),
        }
    }
}

/// The answer for an operation with an outcome, naming the conversation it
/// went into: a chat send's unit once accepted, else the conversation's id
/// (§FS-sending.7).
pub(crate) fn answer_for<T: crate::store::LedgerTx>(
    tx: &mut T,
    on_stream: bool,
    op: &OperationRecord,
    attempted_now: bool,
) -> Result<Answer, crate::error::LedgerError> {
    let conversation = match (&op.unit, op.is_stream_send(on_stream)) {
        (Some(unit), true) => Some(ConversationId::from(unit.clone())),
        _ => tx.conversation(op.conversation)?.map(|c| c.reported),
    };
    Answer::of(op, conversation, attempted_now).ok_or(crate::error::LedgerError::WrongState {
        number: op.number,
        state: op.state,
        wanted: OperationState::Accepted,
    })
}
