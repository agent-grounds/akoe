//! The ledger's answer as each method puts it on the wire (§AR-forge.3,
//! §AR-rpc.2.5, §FS-interfaces.4.1).
//!
//! `reply` answers `accepted` and `unknown`; a reply the network rejected is
//! the error `rejected`, naming the operation and the network's reason, which
//! `akoe-forge` prints as `refused` (§AR-forge.3.1). `send` answers every
//! outcome, `rejected` included, and an operation a person found `sent` says
//! so in its note (§FS-interfaces.4.1.1), as an acceptance answered from the
//! ledger says it was earlier, for a person reading the line
//! (§FS-sending.10.1). A descriptor of an `akoe` version
//! `akoed` does not know is refused; one that does not parse is a malformed
//! request (§AR-forge.4).

use akoe_ledger::{Answer, Note};
use akoe_model::{CallerKey, DescriptorError, Outcome};
use akoe_rpc::RpcError;
use akoe_rpc::answer_send::{ReplyAnswer, SendAnswer};

/// `reply`'s answer, or its `rejected`.
pub(crate) fn reply(a: Answer) -> Result<ReplyAnswer, RpcError> {
    if let (Outcome::Rejected, Some(n)) = (a.outcome, a.operation) {
        let why = match a.note {
            Some(Note::Rejected(why)) if !why.is_empty() => why,
            _ => "no reason given".to_owned(),
        };
        return Err(RpcError::rejected(
            n,
            format!("operation {n} was rejected by the network: {why}"),
        ));
    }
    Ok(ReplyAnswer {
        outcome: a.outcome,
        operation: a.operation,
        note: a.note.as_ref().map(text),
    })
}

/// `send`'s answer, whatever the outcome.
pub(crate) fn send(key: CallerKey, a: Answer) -> SendAnswer {
    let note = match (&a.note, a.found_sent, a.operation) {
        (Some(n), _, _) => Some(text(n)),
        (None, true, Some(n)) => Some(format!(
            "a person found operation {n} sent; the network never acknowledged it"
        )),
        _ => reconciled(&a),
    };
    SendAnswer {
        operation: a.operation,
        key,
        outcome: a.outcome,
        accepted_at: a.accepted_at,
        attempted_now: a.attempted_now,
        conversation: a.conversation,
        note,
    }
}

/// The receipt of an acceptance recorded earlier: no new transmission.
fn reconciled(a: &Answer) -> Option<String> {
    let earlier = a.outcome == Outcome::Accepted && !a.attempted_now;
    let at = a.accepted_at.as_ref().filter(|_| earlier)?;
    Some(format!("accepted earlier at {at}; nothing sent now"))
}

/// A descriptor that does not read: refused for an unknown version,
/// otherwise a malformed request.
pub(crate) fn descriptor(e: &DescriptorError) -> RpcError {
    match akoe_ledger::refusal_of_descriptor(e) {
        Some(refusal) => RpcError::refusal(&refusal),
        None => RpcError::internal(e.to_string()),
    }
}

fn text(note: &Note) -> String {
    match note {
        Note::Unknown(n) => n.to_string(),
        Note::Rejected(why) => why.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::OperationNumber;
    use akoe_model::diagnosis::UnknownNote;
    use akoe_rpc::ErrorCode;

    fn answer(outcome: Outcome, note: Option<Note>) -> Answer {
        Answer {
            operation: Some(OperationNumber(9)),
            outcome,
            found_sent: false,
            accepted_at: None,
            attempted_now: true,
            conversation: None,
            note,
        }
    }

    #[test]
    fn a_rejected_reply_is_the_error_naming_the_operation() {
        // §AR-rpc.2.5: the error rejected serves reply alone.
        let e = reply(answer(
            Outcome::Rejected,
            Some(Note::Rejected("550 no".into())),
        ))
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::Rejected);
        assert_eq!(e.operation, Some(OperationNumber(9)));
        assert_eq!(e.message, "operation 9 was rejected by the network: 550 no");
        let u = Note::Unknown(UnknownNote::Operation(OperationNumber(9)));
        let ok = reply(answer(Outcome::Unknown, Some(u))).unwrap();
        assert_eq!(ok.status(), "unknown");
        assert!(ok.note.unwrap().starts_with("operation 9 may have reached"));
    }

    #[test]
    fn a_send_found_sent_says_a_person_found_it() {
        // §FS-interfaces.4.1.1: accepted, no acceptance time, and a note.
        let mut a = answer(Outcome::Accepted, None);
        a.found_sent = true;
        let s = send("lead-12".parse().unwrap(), a);
        assert_eq!((s.exit_code(), s.accepted_at), (0, None));
        assert!(s.note.unwrap().contains("found operation 9 sent"));
        let r = send(
            "lead-12".parse().unwrap(),
            answer(Outcome::Rejected, Some(Note::Rejected("550 no".into()))),
        );
        assert_eq!((r.exit_code(), r.note.as_deref()), (3, Some("550 no")));
    }

    #[test]
    fn an_acceptance_answered_from_the_ledger_says_it_was_earlier() {
        // §FS-sending.10.1: `accepted earlier at <time>; nothing sent now`.
        let mut a = answer(Outcome::Accepted, None);
        a.accepted_at = Some("2026-10-13T14:02:11Z".parse().unwrap());
        assert_eq!(send("lead-12".parse().unwrap(), a.clone()).note, None);
        a.attempted_now = false;
        let s = send("lead-12".parse().unwrap(), a);
        let line = "accepted earlier at 2026-10-13T14:02:11Z; nothing sent now";
        assert_eq!((s.exit_code(), s.note.as_deref()), (0, Some(line)));
    }
}
