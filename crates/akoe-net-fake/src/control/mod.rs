//! A fake account steered from outside its process (§AR-testing.4).
//!
//! `akoed --features fake-network` runs its fake accounts in its own process,
//! so an end-to-end test cannot reach their script. Instead each account has a
//! directory: the test appends [`Command`]s to [`COMMANDS`], which the fake
//! applies, each once and in order, before every call it serves; and the fake
//! appends a [`Record`] to [`RECORDS`] for every submission, read, settle,
//! acknowledgement and visible act, so the test counts submissions from
//! outside. Each line is one JSON object. Everything written is synthetic
//! fixture data, and nothing here is a log (§FS-privacy.3).

mod apply;

pub use apply::Control;

use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use akoe_model::message::{ObservedMessage, Reaction, Revision, Tombstone};
use akoe_model::{
    ConversationKey, Interval, NativeId, OperationNumber, Outcome, StreamId, Timestamp,
};

/// The file of commands in an account's directory.
pub const COMMANDS: &str = "commands.jsonl";
/// The file of records in an account's directory.
pub const RECORDS: &str = "records.jsonl";

/// One command to a fake account; each mirrors a push onto its
/// [`Script`](crate::Script).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Command {
    /// A conversation every unscripted read finds from now on.
    Mailbox {
        /// The conversation.
        conversation: FileConversation,
    },
    /// The next read fails, naming what did not finish.
    ReadFails {
        /// Such as `read of Sent`.
        what: String,
    },
    /// The next attempt is accepted.
    Accept {
        /// The network's id for the message, where it returns one.
        #[serde(default)]
        network_id: Option<NativeId>,
    },
    /// The next attempt is definitively refused.
    Reject {
        /// The network's reason.
        why: String,
    },
    /// The next attempt reaches the network and gets no acknowledgement.
    Unknown {
        /// What cut it off.
        why: String,
    },
    /// The next attempt's exchange fails at this point.
    Fault {
        /// Where.
        point: FaultPoint,
    },
    /// The next attempt hangs until a `release`.
    Hang,
    /// Answers the oldest hung attempt.
    Release {
        /// The answer.
        outcome: Outcome,
        /// The network's id, for an acceptance.
        #[serde(default)]
        network_id: Option<NativeId>,
    },
    /// The next read waits until a `release-read`, so a test can hold the
    /// account's actor on a read.
    HangRead,
    /// Lets the oldest held read go on.
    ReleaseRead,
    /// The next read of a mail message's headers, for a reply whose newest
    /// message the mail index lacks, waits until a `release-headers`.
    HangHeaders,
    /// Lets the oldest held header read go on.
    ReleaseHeaders {
        /// Whether it finishes; one that does not fails, as a step that
        /// timed out would.
        finished: bool,
    },
    /// The next follow-up, such as a Sent filing, waits until a
    /// `release-follow-up`, as at a server that never answers, then goes on
    /// to its result.
    HangFollowUp,
    /// Lets the oldest held follow-up go on.
    ReleaseFollowUp,
    /// The next follow-up, such as a Sent filing, fails and may be tried
    /// again.
    FollowUpFails {
        /// What cut it off.
        why: String,
    },
    /// The next settle's answer.
    Settle {
        /// The answer.
        answer: SettleAnswer,
    },
    /// A step of the keeper's sessions.
    Step {
        /// The step.
        step: FileStep,
    },
    /// Whether a session whose steps ran out waits for more.
    KeepOpen {
        /// Wait, or end.
        open: bool,
    },
    /// Moves the scripted clocks on.
    Advance {
        /// By this many milliseconds.
        millis: u64,
    },
}

/// A conversation, as a file spells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileConversation {
    /// Where it is.
    pub venue: FileVenue,
    /// Its messages.
    pub messages: Vec<ObservedMessage>,
    /// Its messages' reactions.
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    /// Edits found.
    #[serde(default)]
    pub revisions: Vec<Revision>,
    /// Deletions found.
    #[serde(default)]
    pub tombstones: Vec<Tombstone>,
}

/// A venue, as a file spells it (§FS-names.1.1); a room is its canonical
/// string (§FS-names.3.1), and none means a direct conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FileVenue {
    /// A generic mail thread, named by its `Message-ID`s.
    MailThread {
        /// The ids that name it.
        aliases: Vec<NativeId>,
    },
    /// A stream, such as a chat or a group.
    Stream {
        /// The stream's id.
        id: StreamId,
        /// Its room, if any.
        #[serde(default)]
        room: Option<String>,
        /// Its name, if the network gives one.
        #[serde(default)]
        name: Option<String>,
    },
    /// A native thread.
    Thread {
        /// The thread's id.
        id: NativeId,
        /// Its parent's room, if any.
        #[serde(default)]
        room: Option<String>,
        /// Whether the peer withholds its parent.
        #[serde(default)]
        parent_unknown: bool,
    },
}

/// A point of a send's exchange, as a file spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FaultPoint {
    /// The connection is refused.
    Unreachable,
    /// The handshake fails.
    Handshake,
    /// The destination is refused.
    Destination,
    /// The message is refused after it arrived.
    Content,
    /// The connection breaks mid-message.
    Transfer,
    /// The connection resets before the answer.
    Reset,
    /// No answer comes.
    Silence,
}

/// A settle's answer, as a file spells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SettleAnswer {
    /// Moved, or already archived.
    Settled,
    /// The server offers no `MOVE`.
    NoMove,
    /// The scope reads no archive folder.
    NoArchiveFolder,
    /// The move did not finish.
    Failed,
}

/// A keeper step, as a file spells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FileStep {
    /// Someone's message arrives.
    Deliver {
        /// Its chat or group.
        venue: FileVenue,
        /// The message.
        message: Box<ObservedMessage>,
    },
    /// The owner's message from another client.
    OwnSent {
        /// Its chat or group.
        venue: FileVenue,
        /// The message.
        message: Box<ObservedMessage>,
    },
    /// An edit of a known message.
    Edited(Revision),
    /// A deletion of a known message.
    Deleted(Tombstone),
    /// A reaction.
    Reaction(Reaction),
    /// A gap the session cannot recover.
    Gap(Interval),
    /// The session caught up to the clock.
    CatchUp,
    /// The session caught up to `position`, as a live session is caught up to
    /// the newest message it received (§AR-networks.3).
    CatchUpTo {
        /// The frontier.
        position: Timestamp,
    },
    /// The network answered on the receiving connection.
    Answer,
    /// A probe on another connection answered.
    Probe,
    /// The connection ends.
    Disconnect {
        /// Why, with no content.
        why: String,
    },
}

/// One thing a fake account saw, appended to [`RECORDS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "kebab-case")]
pub enum Record {
    /// A read was made.
    Read,
    /// A mail message's headers were read, for a reply.
    Headers,
    /// An attempt submitted a message, which reached the network or not.
    Submission {
        /// The id rendering assigned.
        native_id: Option<NativeId>,
        /// Whether any byte of it reached the network.
        reached: bool,
    },
    /// A follow-up was asked for.
    FollowUp {
        /// Its operation.
        operation: OperationNumber,
    },
    /// A settle was asked for.
    Settle {
        /// Its conversation.
        conversation: ConversationKey,
    },
    /// A keeper session started on this connection.
    Session {
        /// The connection's number.
        connection: u64,
    },
    /// A message was acknowledged to the network.
    Ack {
        /// The message.
        message: NativeId,
    },
    /// Something a contact could have seen.
    Visible {
        /// What.
        act: String,
    },
    /// A command line that did not parse, skipped.
    Malformed {
        /// Its line number, from 1.
        line: usize,
    },
}

/// Appends `command` to the account directory's commands.
pub fn send(dir: &Path, command: &Command) -> io::Result<()> {
    append(&dir.join(COMMANDS), command)
}

/// Every record the account directory holds, in order.
pub fn records(dir: &Path) -> io::Result<Vec<Record>> {
    let file = match std::fs::File::open(dir.join(RECORDS)) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    io::BufReader::new(file)
        .lines()
        .map(|line| serde_json::from_str(&line?).map_err(io::Error::other))
        .collect()
}

pub(crate) fn append<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let mut line = serde_json::to_string(value).map_err(io::Error::other)?;
    line.push('\n');
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}
