//! The error answer and its codes (§AR-rpc.1, §AR-rpc.3).
//!
//! An error answer is `{"error": {"code": …, "message": …, "operation": …}}`,
//! and a `not-found` also carries `of`. The message is the diagnosis without
//! the account, which the clients put in front (§AR-forge.1); `operation` is
//! the operation the diagnosis names, or `null`. An `unknown` outcome is an
//! answer, not an error.

use std::fmt;

use serde::{Deserialize, Serialize};

use akoe_model::OperationNumber;
use akoe_model::diagnosis::{CannotVouch, Refusal, SettleRefusal};

use crate::exit;
use crate::socket::{Method, Socket};

/// An error's code (§AR-rpc.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    /// Admission refused it, or the account cannot do what was asked; nothing
    /// was admitted or changed.
    Refused,
    /// A network act that is not an operation did not finish, such as a settle
    /// whose move was cut off; asking again finishes it.
    Failed,
    /// Admitted, and the network definitively refused it.
    Rejected,
    /// The source cannot vouch now.
    CannotVouch,
    /// The account cannot answer now: it is out for a restart, or its store
    /// did not open, so nothing was looked up, admitted or changed; asked
    /// again once it is back, it answers (§AR-rpc.3).
    Unavailable,
    /// No such source, account, conversation or operation, named by `of`.
    NotFound,
    /// This socket does not grant this method.
    WrongSocket,
    /// A defect in `akoed`, or a request it cannot read.
    Internal,
}

/// What a `not-found` did not find (§AR-rpc.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotFoundOf {
    /// A provider name no configured source has (§AR-rpc.2.2).
    Source,
    /// An account Akoe does not know.
    Account,
    /// A conversation the account does not hold.
    Conversation,
    /// An operation the ledger does not hold.
    Operation,
}

/// An error answer (§AR-rpc.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub struct RpcError {
    /// The code.
    pub code: ErrorCode,
    /// The diagnosis, without the account.
    pub message: String,
    /// The operation the diagnosis names.
    #[serde(default)]
    pub operation: Option<OperationNumber>,
    /// For `not-found`, what was not found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<NotFoundOf>,
    /// For a request of a protocol version `akoed` does not speak, the
    /// versions it speaks (§AR-rpc.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versions: Option<Vec<u32>>,
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl ErrorCode {
    /// The exit code `akoe` leaves with for this error; `failed` has none,
    /// since no `akoe` command settles (§AR-rpc.3).
    pub fn akoe_exit(self) -> Option<u8> {
        match self {
            ErrorCode::Refused => Some(exit::REFUSED),
            ErrorCode::Failed => None,
            ErrorCode::Rejected => Some(exit::REJECTED),
            ErrorCode::CannotVouch | ErrorCode::Unavailable => Some(exit::CANNOT_VOUCH),
            ErrorCode::NotFound => Some(exit::NOT_FOUND),
            ErrorCode::WrongSocket => Some(exit::WRONG_SOCKET),
            ErrorCode::Internal => Some(exit::INTERNAL),
        }
    }
}

impl RpcError {
    /// An error with `code` and `message`, naming no operation.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            operation: None,
            of: None,
            versions: None,
        }
    }

    /// The same error, naming `operation`.
    pub fn with_operation(mut self, operation: Option<OperationNumber>) -> Self {
        self.operation = operation;
        self
    }

    /// Admission's refusal: `refused`, or `cannot-vouch` for a keeper without
    /// its lease and unreadable reply headers (§AR-ledger.2).
    pub fn refusal(refusal: &Refusal) -> Self {
        let code = if refusal.is_cannot_vouch() {
            ErrorCode::CannotVouch
        } else {
            ErrorCode::Refused
        };
        Self::new(code, refusal.to_string()).with_operation(refusal.operation())
    }

    /// A source that cannot vouch (§FS-record.1.2, §FS-record.3.2).
    pub fn cannot_vouch(why: &CannotVouch) -> Self {
        Self::new(ErrorCode::CannotVouch, why.to_string())
    }

    /// Settle refused, with the account's diagnosis (§AR-rpc.2.3).
    pub fn settle_refused(why: &SettleRefusal) -> Self {
        Self::new(ErrorCode::Refused, why.to_string())
    }

    /// Settle did not finish (§AR-rpc.2.3).
    pub fn settle_failed(why: impl Into<String>) -> Self {
        Self::new(ErrorCode::Failed, why)
    }

    /// An operation the network definitively refused (§AR-rpc.3).
    pub fn rejected(operation: OperationNumber, why: impl Into<String>) -> Self {
        Self::new(ErrorCode::Rejected, why).with_operation(Some(operation))
    }

    /// Nothing of kind `of` named `what` (§AR-rpc.1).
    pub fn not_found(of: NotFoundOf, what: impl fmt::Display) -> Self {
        let noun = match of {
            NotFoundOf::Source => "source",
            NotFoundOf::Account => "account",
            NotFoundOf::Conversation => "conversation",
            NotFoundOf::Operation => "operation",
        };
        let mut e = Self::new(ErrorCode::NotFound, format!("no such {noun}: {what}"));
        e.of = Some(of);
        e
    }

    /// A method sent on a socket that does not grant it (§AR-rpc.1).
    pub fn wrong_socket(method: Method, socket: Socket) -> Self {
        Self::new(
            ErrorCode::WrongSocket,
            format!(
                "{} is not answered on {}; it belongs on {}",
                method.name(),
                socket.file_name(),
                method.socket().file_name()
            ),
        )
    }

    /// A defect, or a request `akoed` cannot read.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::diagnosis::StaleCause;

    #[test]
    fn codes_and_exits_as_the_table_gives_them() {
        // §AR-rpc.3's table.
        let table = [
            (ErrorCode::Refused, "refused", Some(2)),
            (ErrorCode::Failed, "failed", None),
            (ErrorCode::Rejected, "rejected", Some(3)),
            (ErrorCode::CannotVouch, "cannot-vouch", Some(4)),
            (ErrorCode::Unavailable, "unavailable", Some(4)),
            (ErrorCode::NotFound, "not-found", Some(5)),
            (ErrorCode::WrongSocket, "wrong-socket", Some(77)),
            (ErrorCode::Internal, "internal", Some(70)),
        ];
        for (code, word, exit) in table {
            assert_eq!(serde_json::to_string(&code).unwrap(), format!("\"{word}\""));
            assert_eq!(code.akoe_exit(), exit);
        }
    }

    #[test]
    fn a_refusal_carries_its_code_and_operation() {
        let blocked = Refusal::Blocked {
            operation: OperationNumber(10),
            attempting: false,
        };
        let e = RpcError::refusal(&blocked);
        assert_eq!(e.code, ErrorCode::Refused);
        assert_eq!(e.operation, Some(OperationNumber(10)));
        assert_eq!(e.message, "blocked: operation 10 may have been accepted");
        let lease = RpcError::refusal(&Refusal::CannotVouchNewest);
        assert_eq!(lease.code, ErrorCode::CannotVouch);
        let stale = Refusal::Stale(StaleCause::FoundSent {
            operation: OperationNumber(4),
        });
        assert_eq!(
            RpcError::refusal(&stale).operation,
            Some(OperationNumber(4))
        );
    }

    #[test]
    fn not_found_names_what() {
        let e = RpcError::not_found(NotFoundOf::Conversation, 17);
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(json["code"], "not-found");
        assert_eq!(json["of"], "conversation");
        assert!(json["operation"].is_null());
        assert!(json.get("versions").is_none());
    }
}
