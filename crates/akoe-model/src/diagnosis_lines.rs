//! The source failures, settle refusals and `unknown` notes, and the lines
//! the clients print them in (§FS-record.1.2, §AR-rpc.2.3, §AR-forge.1).

use std::fmt;

use crate::ids::OperationNumber;
use crate::name::AccountName;
use crate::time::{CalendarDate, Interval};

/// Why a source cannot vouch for its account now (§FS-record.1.2,
/// §FS-record.3.2); code `cannot-vouch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CannotVouch {
    /// The keeper's newest evidence is older than its maximum lease age
    /// (§FS-record.3.7).
    NoEvidence {
        /// How old the newest evidence is, in whole seconds rounded up.
        seconds: u64,
    },
    /// The keeper has not earned a lease since its session started.
    NoLease,
    /// The keeper's session ended.
    SessionEnded,
    /// A gap no person has acknowledged (§FS-record.3.4).
    Gap(Interval),
    /// A step of the read did not finish, such as `read of Sent`.
    ReadIncomplete(String),
    /// The record quota is full (§FS-record.4.3).
    QuotaFull {
        /// The quota, in bytes.
        bytes: u64,
    },
    /// A native thread whose parent room is unknown, in a scope that does not
    /// read every room with `all` (§AR-networks.7).
    UnsupportedMapping,
}

/// Why an account cannot settle, or the server refused the move
/// (§FS-interfaces.3.3, §AR-rpc.2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettleRefusal {
    /// A stream: a chat is its own venue.
    Stream,
    /// A native thread on a network with no archive of the owner's own.
    NoArchiveOfOwnersOwn(&'static str),
    /// A mail account whose scope reads no archive folder.
    NoArchiveFolder,
    /// An IMAP server that does not offer `MOVE`.
    NoMove,
    /// A Gmail account, until a Gmail test account has proven the move.
    GmailUnproven,
    /// The server refused the move; nothing moved.
    ServerRefused(String),
}

/// The note of an `unknown` answer (§FS-interfaces.3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnknownNote {
    /// An operation that may have reached the network.
    Operation(OperationNumber),
    /// A new request on an account restored and not yet released
    /// (§FS-record.2.3).
    Restored {
        /// The account.
        account: AccountName,
        /// The copy's date.
        copy: CalendarDate,
    },
}

impl fmt::Display for CannotVouch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CannotVouch::NoEvidence { seconds } => {
                write!(f, "cannot vouch: no network evidence for {seconds}s")
            }
            CannotVouch::NoLease => f.write_str("cannot vouch: the session has not caught up"),
            CannotVouch::SessionEnded => f.write_str("cannot vouch: the session ended"),
            CannotVouch::Gap(interval) => write!(f, "messages {interval} cannot be recovered"),
            CannotVouch::ReadIncomplete(what) => write!(f, "{what} did not finish"),
            CannotVouch::QuotaFull { bytes } => write!(f, "record quota {bytes} bytes reached"),
            CannotVouch::UnsupportedMapping => f.write_str(
                "cannot vouch: a native thread's parent room cannot be established, and this \
                 scope does not read every room with all",
            ),
        }
    }
}

impl fmt::Display for SettleRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettleRefusal::Stream => f.write_str("a chat is never archived"),
            SettleRefusal::NoArchiveOfOwnersOwn(network) => {
                write!(f, "a {network} thread has no archive of the owner's own")
            }
            SettleRefusal::NoArchiveFolder => {
                f.write_str("no archive folder in this account's scope")
            }
            SettleRefusal::NoMove => f.write_str("this IMAP server does not offer MOVE"),
            SettleRefusal::GmailUnproven => {
                f.write_str("settle on Gmail waits for a Gmail test account to prove the move")
            }
            SettleRefusal::ServerRefused(why) => write!(f, "the server refused the move: {why}"),
        }
    }
}

impl fmt::Display for UnknownNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnknownNote::Operation(n) => write!(
                f,
                "operation {n} may have reached the network; resolve it with akoe resolve"
            ),
            UnknownNote::Restored { account, copy } => write!(
                f,
                "restored from a copy of {copy}; this reply may have gone out after the copy; \
                 check what was sent since and run akoe release-restore {account}"
            ),
        }
    }
}

/// `<account>: <diagnosis>`, the line a source's failure starts with
/// (§AR-forge.1).
pub fn line(account: &AccountName, diagnosis: impl fmt::Display) -> String {
    format!("{account}: {diagnosis}")
}

/// `<account>: <diagnosis>; nothing sent`, a typed `refused` reply's note
/// (§AR-forge.3).
pub fn refused_note(account: &AccountName, diagnosis: impl fmt::Display) -> String {
    format!("{account}: {diagnosis}; nothing sent")
}

/// `<account>: refused: <diagnosis>`, `akoe`'s line for a refusal
/// (§AR-rpc.3).
pub fn refused_line(account: &AccountName, diagnosis: impl fmt::Display) -> String {
    format!("{account}: refused: {diagnosis}")
}

/// `<account>: refused: settle: <why>`, `akoe-forge settle`'s line
/// (§AR-forge.6).
pub fn settle_refused_line(account: &AccountName, why: impl fmt::Display) -> String {
    format!("{account}: refused: settle: {why}")
}

/// `<account>: settle failed: <why>` (§AR-forge.6).
pub fn settle_failed_line(account: &AccountName, why: impl fmt::Display) -> String {
    format!("{account}: settle failed: {why}")
}
