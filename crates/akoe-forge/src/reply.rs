//! `reply`: every result Akoe can give is a typed answer on stdout with exit 0
//! (§AR-forge.3, §FS-interfaces.3.2).
//!
//! `accepted` and `unknown` are `akoed`'s answers. Its errors `refused`,
//! `rejected`, `cannot-vouch` and a `not-found` of a conversation each mean
//! nothing was sent, so they print `{"status": "refused", "note": …}`, the note
//! built from the error's message (§AR-rpc.3). Every other error is a failure,
//! which ephor holds as uncertain and keeps the send pending: Akoe could not
//! answer at all, as for an account `unavailable`, out for a restart or with
//! no open store, where no lookup could run.

use serde::Serialize;

use akoe_model::diagnosis::{UnknownNote, line, refused_note};
use akoe_model::{AccountName, Outcome};
use akoe_rpc::answer_send::ReplyAnswer;
use akoe_rpc::{ClientError, ErrorCode, NotFoundOf, RpcError};

use crate::failure::Failure;

/// ephor's typed reply outcome (its `reply_response`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum ReplyStatus {
    /// Accepted now, found accepted, or found sent by a person.
    Accepted,
    /// May have reached the network; ephor holds the send for the person.
    Unknown {
        /// Names the operation, or the copy a restored account came from.
        note: String,
    },
    /// Nothing was sent; ephor ends the saved send and keeps the draft.
    Refused {
        /// The account's diagnosis, ending `; nothing sent`.
        note: String,
    },
}

/// What a reply prints, or the failure it is.
pub fn answer(
    account: &AccountName,
    result: Result<ReplyAnswer, ClientError>,
) -> Result<ReplyStatus, Failure> {
    match result {
        Ok(a) => Ok(from_answer(account, a)),
        Err(ClientError::Rpc(e)) if means_nothing_sent(&e) => Ok(ReplyStatus::Refused {
            note: refused_note(account, &e.message),
        }),
        Err(e) => Err(Failure::from_client(account, &e)),
    }
}

fn from_answer(account: &AccountName, a: ReplyAnswer) -> ReplyStatus {
    match a.outcome {
        Outcome::Accepted => ReplyStatus::Accepted,
        Outcome::Unknown => {
            let note = match (a.note, a.operation) {
                (Some(note), _) => note,
                (None, Some(n)) => UnknownNote::Operation(n).to_string(),
                (None, None) => "this reply may have reached the network".to_owned(),
            };
            ReplyStatus::Unknown {
                note: line(account, note),
            }
        }
        Outcome::Rejected => ReplyStatus::Refused {
            note: refused_note(
                account,
                a.note.as_deref().unwrap_or("rejected by the network"),
            ),
        },
    }
}

/// Whether an error means nothing was sent, which is all ephor's `refused`
/// may mean (§AR-forge.3).
fn means_nothing_sent(e: &RpcError) -> bool {
    match e.code {
        ErrorCode::Refused | ErrorCode::Rejected | ErrorCode::CannotVouch => true,
        ErrorCode::NotFound => e.of == Some(NotFoundOf::Conversation),
        ErrorCode::Unavailable
        | ErrorCode::Failed
        | ErrorCode::WrongSocket
        | ErrorCode::Internal => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::OperationNumber;
    use akoe_model::diagnosis::{Refusal, StaleCause};
    use serde_json::json;

    fn wa_me() -> AccountName {
        "wa-me".parse().unwrap()
    }

    fn printed(r: Result<ReplyAnswer, ClientError>) -> serde_json::Value {
        serde_json::to_value(answer(&wa_me(), r).unwrap()).unwrap()
    }

    #[test]
    fn the_lease_example_answers_three_typed_outcomes() {
        // §AR-forge.3's second example: 7 accepted, 10 unknown, a new one refused.
        let accepted = ReplyAnswer {
            outcome: Outcome::Accepted,
            operation: Some(OperationNumber(7)),
            note: None,
        };
        assert_eq!(printed(Ok(accepted)), json!({"status": "accepted"}));
        let unknown = ReplyAnswer {
            outcome: Outcome::Unknown,
            operation: Some(OperationNumber(10)),
            note: None,
        };
        assert_eq!(
            printed(Ok(unknown)),
            json!({"status": "unknown", "note": "wa-me: operation 10 may have reached the network; resolve it with akoe resolve"})
        );
        let lease = ClientError::Rpc(RpcError::refusal(&Refusal::CannotVouchNewest));
        assert_eq!(
            printed(Err(lease))["status"],
            "refused",
            "a keeper without its lease is refused, not failed"
        );
    }

    #[test]
    fn errors_that_mean_nothing_sent_are_refused_and_the_rest_fail() {
        let stale = RpcError::refusal(&Refusal::Stale(StaleCause::FoundSent {
            operation: OperationNumber(4),
        }));
        let rejected = RpcError::rejected(OperationNumber(12), "operation 12 was rejected: 550");
        let gone = RpcError::not_found(NotFoundOf::Conversation, 17);
        for e in [stale, rejected, gone] {
            let p = printed(Err(ClientError::Rpc(e.clone())));
            assert_eq!(p["status"], "refused");
            assert_eq!(p["note"], format!("wa-me: {}; nothing sent", e.message));
        }
        for (e, code) in [
            (RpcError::not_found(NotFoundOf::Account, "wa-me"), 1),
            (RpcError::not_found(NotFoundOf::Source, "wa-me-x"), 1),
            (RpcError::internal("defect"), 70),
            (
                RpcError::wrong_socket(akoe_rpc::Method::Reply, akoe_rpc::Socket::Read),
                70,
            ),
            (RpcError::settle_failed("cut off"), 1),
            // §AR-forge.3: an account out for its restart had no ledger to look in.
            (
                RpcError::new(
                    ErrorCode::Unavailable,
                    "cannot vouch: the account is restarting; ask again",
                ),
                1,
            ),
        ] {
            let f = answer(&wa_me(), Err(ClientError::Rpc(e))).unwrap_err();
            assert_eq!(f.code, code, "{}", f.line);
        }
    }
}
