//! A failure: a non-zero exit and one line on stderr that starts with the
//! account and carries a word ephor's line picker looks for (§AR-forge.1).
//!
//! An unreachable `akoed` says `connection refused`, so ephor marks the
//! source unreachable rather than broken, and exits 69; a defect, in `akoed`
//! or in reaching the wrong socket, exits 70; every other failure exits 1
//! (§AR-forge.3, §AR-rpc.3). The line names the account, never the source,
//! since `akoe-forge` does not parse `provider`.

use std::fmt;

use akoe_model::AccountName;
use akoe_model::diagnosis::line;
use akoe_rpc::{ClientError, ErrorCode, RpcError, exit};

/// The words ephor's line picker looks for (§AR-forge.1).
pub const PICKED_WORDS: [&str; 4] = ["failed", "refused", "cannot", "unable to"];

/// A failure as ephor reads it: one stderr line and the exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The line, without its newline.
    pub line: String,
    /// The exit code, never 0.
    pub code: u8,
}

/// Who the line names: the block's account, or `akoe-forge` itself when the
/// request did not say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    /// The block's account.
    Account(AccountName),
    /// No account could be read.
    Forge,
}

impl fmt::Display for Who {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Who::Account(a) => a.fmt(f),
            Who::Forge => f.write_str("akoe-forge"),
        }
    }
}

impl Failure {
    /// A failure with `code`, its line starting with `who`.
    pub fn new(who: &Who, diagnosis: impl fmt::Display, code: u8) -> Self {
        Self {
            line: format!("{who}: {diagnosis}"),
            code,
        }
    }

    /// The failure a call to `akoed` ended in.
    pub fn from_client(account: &AccountName, e: &ClientError) -> Self {
        let line = |d: &dyn fmt::Display| line(account, d);
        match e {
            ClientError::Unreachable { path, .. } => Self {
                line: line(&format!("akoed connection refused at {}", path.display())),
                code: exit::UNREACHABLE,
            },
            ClientError::Denied { path } => Self {
                line: line(&format!(
                    "cannot connect to akoed at {}: permission denied",
                    path.display()
                )),
                code: exit::UNREACHABLE,
            },
            ClientError::Io(io) => Self {
                line: line(&format!("the connection to akoed failed: {io}")),
                code: exit::UNREACHABLE,
            },
            ClientError::Malformed(_) => Self {
                line: line(e),
                code: exit::INTERNAL,
            },
            ClientError::Rpc(rpc) => Self::from_rpc(account, rpc),
        }
    }

    /// The failure an error answer is, for `messages`, `settle` and the
    /// errors a reply cannot type.
    pub fn from_rpc(account: &AccountName, e: &RpcError) -> Self {
        let code = match e.code {
            ErrorCode::WrongSocket | ErrorCode::Internal => exit::INTERNAL,
            _ => exit::FORGE_FAILURE,
        };
        Self {
            line: line(account, picked(e.code, &e.message)),
            code,
        }
    }
}

/// The message as it stands where it already carries a picked word, and
/// otherwise led by the word its code means.
pub fn picked(code: ErrorCode, message: &str) -> String {
    let lower = message.to_lowercase();
    if PICKED_WORDS.iter().any(|w| lower.contains(w)) {
        return message.to_owned();
    }
    let word = match code {
        ErrorCode::Refused | ErrorCode::Rejected => "refused",
        ErrorCode::CannotVouch | ErrorCode::Unavailable => "cannot vouch",
        ErrorCode::Failed | ErrorCode::NotFound | ErrorCode::WrongSocket | ErrorCode::Internal => {
            "failed"
        }
    };
    format!("{word}: {message}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::diagnosis::CannotVouch;
    use akoe_rpc::NotFoundOf;
    use std::path::PathBuf;

    fn mail_me() -> AccountName {
        "mail-me".parse().unwrap()
    }

    #[test]
    fn a_stopped_akoed_is_connection_refused_and_exits_69() {
        // §AR-forge.1's example.
        let e = ClientError::Unreachable {
            path: PathBuf::from("/run/akoe/read.sock"),
            source: std::io::Error::from(std::io::ErrorKind::ConnectionRefused),
        };
        let f = Failure::from_client(&mail_me(), &e);
        assert_eq!(
            f.line,
            "mail-me: akoed connection refused at /run/akoe/read.sock"
        );
        assert_eq!(f.code, 69);
    }

    #[test]
    fn every_line_carries_a_picked_word() {
        let cases = [
            RpcError::cannot_vouch(&CannotVouch::NoEvidence { seconds: 121 }),
            RpcError::cannot_vouch(&CannotVouch::ReadIncomplete("read of Sent".into())),
            RpcError::cannot_vouch(&CannotVouch::QuotaFull { bytes: 10 }),
            RpcError::not_found(NotFoundOf::Account, "mail-me"),
            RpcError::internal("defect"),
        ];
        for e in cases {
            let f = Failure::from_rpc(&mail_me(), &e);
            assert!(f.line.starts_with("mail-me: "), "{}", f.line);
            assert!(
                PICKED_WORDS.iter().any(|w| f.line.contains(w)),
                "{}",
                f.line
            );
            assert_ne!(f.code, 0);
        }
        let incomplete =
            RpcError::cannot_vouch(&CannotVouch::ReadIncomplete("read of Sent".into()));
        assert_eq!(
            Failure::from_rpc(&mail_me(), &incomplete).line,
            "mail-me: cannot vouch: read of Sent did not finish"
        );
        assert_eq!(
            Failure::from_rpc(&mail_me(), &RpcError::internal("x")).code,
            70
        );
    }
}
