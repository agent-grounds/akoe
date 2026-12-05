//! `akoe`'s command line: the four commands for programs, the commands that
//! read, and the person's commands on the admin socket (§FS-interfaces.4,
//! §FS-interfaces.7).
//!
//! The arguments are parsed into the model's types, so a name or an id Akoe
//! could never hold is a usage error before `akoed` is asked. Everything else
//! is passed on as it stands: a descriptor and a row key are read in `akoed`
//! (§AR-rpc.2.2).

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

use akoe_model::{
    AccountName, CallerKey, ConversationId, Finding, GapId, OperationNumber, ProjectName,
};

/// `akoe`.
#[derive(Debug, Parser)]
#[command(
    name = "akoe",
    version,
    about = "Akoe's command line: send and read for programs, and a person's commands"
)]
pub struct Cli {
    /// The command.
    #[command(subcommand)]
    pub command: Command,
}

/// Every command (§FS-interfaces.4, §FS-interfaces.7).
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Send a new conversation's first message, or a reply, under a caller key.
    Send(SendArgs),
    /// Print a thread, or a unit's or stream's whole stream.
    Thread {
        /// The account.
        #[arg(long)]
        account: AccountName,
        /// A thread's id, a unit's id `<stream>~<n>`, or a stream's id.
        conversation: ConversationId,
    },
    /// Print an operation's recorded outcome; exits by it.
    Operation {
        /// The account.
        #[arg(long)]
        account: AccountName,
        /// The caller key: the newest operation with it.
        #[arg(long, conflicts_with = "number", required_unless_present = "number")]
        key: Option<CallerKey>,
        /// The operation's number.
        number: Option<OperationNumber>,
    },
    /// Observe the account once; exits 0 when someone else wrote after the
    /// cursor, 75 when nobody did.
    Wait {
        /// The account.
        #[arg(long)]
        account: AccountName,
        /// The cursor the last wait printed.
        #[arg(long)]
        after: String,
    },
    /// Report whether each account vouches, and why not.
    Status,
    /// Write the akoe:attention answer to the file $EPHOR_ANSWER names.
    Attention,
    /// Read Akoe's configuration as it applies it.
    Config {
        /// What to read.
        #[command(subcommand)]
        what: ConfigCommand,
    },
    /// Pair an account and confirm the scope it reads.
    Pair {
        /// The account.
        account: AccountName,
    },
    /// Retire one unit: `<account> <conversation>`, or ephor's `<row key>`.
    Retire(UnitArgs),
    /// Delete a retired unit's words: `<account> <conversation>`, or `<row key>`.
    Purge(UnitArgs),
    /// Record a person's finding on an unknown operation.
    Resolve {
        /// The account.
        account: AccountName,
        /// The operation.
        operation: OperationNumber,
        /// What the person found.
        finding: FindingArg,
    },
    /// Acknowledge a gap's interval, for good.
    AckGap {
        /// The account.
        account: AccountName,
        /// The gap's number.
        gap: GapId,
        /// List a receipt in akoe:attention for this many days.
        #[arg(long)]
        receipt: Option<u32>,
    },
    /// Give the account's conversations new ids.
    ResetIdentity {
        /// The account.
        account: AccountName,
    },
    /// Copy every account's record into a directory.
    Backup {
        /// The directory.
        directory: PathBuf,
    },
    /// Restore the records a backup wrote.
    Restore {
        /// The directory.
        directory: PathBuf,
    },
    /// Release a restored account, so it admits new sends again.
    ReleaseRestore {
        /// The account.
        account: AccountName,
    },
    /// Apply a changed configuration.
    Reload,
}

/// `akoe config`'s two reads.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Each account's scope, senders, rooms seen, exclusions and gaps.
    Show,
    /// What Akoe proposes for ephor's configuration, to paste from.
    Sources,
}

/// `akoe send`'s arguments (§FS-interfaces.4.1).
#[derive(Debug, Args)]
pub struct SendArgs {
    /// The account.
    #[arg(long)]
    pub account: AccountName,
    /// The project sending, recorded as provenance.
    #[arg(long = "as")]
    pub as_project: ProjectName,
    /// The caller's key for this send.
    #[arg(long)]
    pub key: CallerKey,
    /// The file holding the body.
    #[arg(long)]
    pub body_file: PathBuf,
    /// A label the sender applies, whose room the thread joins.
    #[arg(long)]
    pub label: Option<String>,
    /// A recipient of a new conversation, repeatable.
    #[arg(long, required_unless_present = "reply_to")]
    pub to: Vec<String>,
    /// A copy recipient of a new mail, repeatable.
    #[arg(long, conflicts_with = "reply_to")]
    pub cc: Vec<String>,
    /// A new mail's subject.
    #[arg(long, conflicts_with = "reply_to")]
    pub subject: Option<String>,
    /// The descriptor `akoe thread` printed, for a reply.
    #[arg(long, conflicts_with = "to")]
    pub reply_to: Option<String>,
}

/// A unit by account and id, or by ephor's row key (§AR-rpc.2.2).
#[derive(Debug, Args)]
pub struct UnitArgs {
    /// The account, or a row key `<provider>:<id>` as ephor shows it.
    pub first: String,
    /// The unit's id, after an account.
    pub conversation: Option<ConversationId>,
}

/// `sent` or `not-sent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FindingArg {
    /// The person found it sent.
    Sent,
    /// The person found it not sent.
    NotSent,
}

impl From<FindingArg> for Finding {
    fn from(f: FindingArg) -> Self {
        match f {
            FindingArg::Sent => Finding::Sent,
            FindingArg::NotSent => Finding::NotSent,
        }
    }
}
