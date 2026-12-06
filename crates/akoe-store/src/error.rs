//! What a store call can fail with (§AR-store).
//!
//! An error names keys, versions and byte counts only, never a message's
//! words, an address or a network id, so a caller may log it as it stands
//! (§AR-overview.6, §FS-privacy.2.3).

use std::fmt;

use akoe_model::{Finding, OperationNumber, OperationState};

/// A store call's result.
pub type Result<T> = std::result::Result<T, StoreError>;

/// Why a store call failed.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite failed.
    #[error("the store failed: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// A file could not be read or written: a backup, a restore, a directory.
    #[error("the store's file failed: {0}")]
    Io(#[from] std::io::Error),
    /// The file's schema is newer than this Akoe; `akoed` refuses to start on
    /// it rather than read it (§AR-store.1).
    #[error("store version {found} is newer than this akoe")]
    TooNew {
        /// The file's `user_version`.
        found: u32,
        /// The newest version this Akoe migrates to.
        supported: u32,
    },
    /// A restore's copy is not a store: SQLite cannot read it, it fails its
    /// check, or it holds no schema or no account (§AR-store.5.1).
    #[error("the copy is not a store akoe wrote")]
    NotAStore,
    /// The commit would have taken the record past the account's quota, so it
    /// was not made (§AR-store.5, §FS-record.4.3).
    #[error("record quota {bytes} bytes reached")]
    QuotaFull {
        /// The declared quota.
        bytes: u64,
    },
    /// A row the call names is not in the store.
    #[error("no such {0}")]
    NotFound(Missing),
    /// The operation's state does not allow the change asked for: an outcome
    /// never changes (§AR-ledger.1), and only an `unknown` with no finding
    /// takes one (§AR-ledger.6).
    #[error("operation {operation} is {state}{}", finding_suffix(*.finding))]
    State {
        /// The operation.
        operation: OperationNumber,
        /// Its recorded state.
        state: OperationState,
        /// Its finding, if a person recorded one.
        finding: Option<Finding>,
    },
    /// A write would break a rule the record keeps: a membership is written
    /// once, a native id names one conversation, a sealed unit takes no member.
    #[error("refused: {0}")]
    Conflict(&'static str),
    /// A purge refused, naming why (§AR-store.5).
    #[error("refused: purge: {0}")]
    PurgeRefused(PurgeRefusal),
    /// A value in the file does not parse as what its column holds.
    #[error("the store holds a value it cannot read in {0}")]
    Corrupt(&'static str),
}

fn finding_suffix(f: Option<Finding>) -> String {
    f.map(|f| format!(", found {f}")).unwrap_or_default()
}

/// What a [`StoreError::NotFound`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// A conversation key.
    Conversation,
    /// A unit.
    Unit,
    /// An operation number.
    Operation,
    /// A message.
    Message,
    /// A gap.
    Gap,
    /// A follow-up.
    FollowUp,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Missing::Conversation => "conversation",
            Missing::Unit => "unit",
            Missing::Operation => "operation",
            Missing::Message => "message",
            Missing::Gap => "gap",
            Missing::FollowUp => "follow-up",
        })
    }
}

/// Why a purge refused (§AR-store.5, §FS-record.4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PurgeRefusal {
    /// The unit is not retired.
    NotRetired,
    /// Its conversation has an `unknown` operation with no finding.
    Unknown(OperationNumber),
    /// An operation whose frozen bytes the purge would delete is admitted or
    /// attempting: once accepted it owes the Sent filing, which submits them.
    InFlight(OperationNumber),
    /// An operation whose frozen bytes the purge would delete still owes a
    /// follow-up, which submits those bytes.
    FollowUpPending(OperationNumber),
}

impl fmt::Display for PurgeRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PurgeRefusal::NotRetired => f.write_str("the unit is not retired"),
            PurgeRefusal::Unknown(op) => {
                write!(f, "operation {op} may have been accepted; resolve it first")
            }
            PurgeRefusal::InFlight(op) => {
                write!(f, "operation {op} is being sent; wait for its outcome")
            }
            PurgeRefusal::FollowUpPending(op) => {
                write!(f, "operation {op} still owes a follow-up")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_name_versions_and_numbers_only() {
        // §AR-store.1's example: akoed 0.2 on a version-3 store.
        let e = StoreError::TooNew {
            found: 3,
            supported: 2,
        };
        assert_eq!(e.to_string(), "store version 3 is newer than this akoe");
        // §FS-record.4.3's example.
        let q = StoreError::QuotaFull { bytes: 2147483648 };
        assert_eq!(q.to_string(), "record quota 2147483648 bytes reached");
        let s = StoreError::State {
            operation: OperationNumber(10),
            state: OperationState::Unknown,
            finding: Some(Finding::Sent),
        };
        assert_eq!(s.to_string(), "operation 10 is unknown, found sent");
        let p = StoreError::PurgeRefused(PurgeRefusal::FollowUpPending(OperationNumber(41)));
        assert_eq!(
            p.to_string(),
            "refused: purge: operation 41 still owes a follow-up"
        );
    }
}
