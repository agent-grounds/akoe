//! `messages`: `akoed`'s units printed as ephor's conversations, one unit one
//! conversation with exactly one thread (§AR-forge.2, §FS-interfaces.3.1).
//!
//! Every field is `akoed`'s; `akoe-forge` adds none. It never sets `terminal`,
//! never puts `react` on a message, and drops what only `akoe thread` shows,
//! the operation and the `as` project, since nothing in the forge answer names
//! the project (§FS-names.3.4). It keeps each unit's order and its first
//! message, and keeps `when` unique per author within a unit: the later of two
//! messages of one author at one instant, in native order, gains the smallest
//! step the network's precision allows, the same on every refresh.

use std::collections::HashSet;

use serde::Serialize;

use akoe_model::message::{Attachment, TaskState};
use akoe_model::{PersonId, Reason, ReplyDescriptor, Room, TimePrecision, Timestamp};
use akoe_rpc::answer_read::MessagesAnswer;
use akoe_rpc::views::{MessageView, ReactionView, UnitView};

/// One conversation, as ephor's `messages_response` holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Conversation {
    /// The unit's reported id.
    pub id: String,
    /// Its title.
    pub title: String,
    /// The network's link, where it issues one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When it last moved.
    pub updated_at: Timestamp,
    /// Its room; absent for a direct conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<Room>,
    /// Its reasons, `[]` for a direct conversation.
    pub reasons: Vec<Reason>,
    /// Exactly one thread.
    pub threads: Vec<Thread>,
}

/// The unit's one thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Thread {
    /// Every member, in order.
    pub messages: Vec<Message>,
    /// The reply descriptor, only where `akoed` put one (§AR-forge.4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyDescriptor>,
}

/// One message, with Akoe's own keys ephor ignores.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    /// Its author, by address.
    pub author: PersonId,
    /// Whether one of the owner's identities wrote it.
    pub mine: bool,
    /// When it was first sent, unique per author within the unit.
    pub when: Timestamp,
    /// The newest revision's words, or the deletion text.
    pub text: String,
    /// Its files; absent where files are not observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
    /// Its reactions; absent where the network does not report them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reactions: Option<Vec<ReactionView>>,
    /// Its native task's state, where the network tracks one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<Task>,
    /// Its revision.
    pub revision: u32,
    /// Whether it was edited.
    pub edited: bool,
    /// Whether it was deleted.
    pub deleted: bool,
    /// The author's display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
}

/// ephor's task object; Akoe declares no tasks, so it carries the state alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Task {
    /// `open` or `resolved`.
    pub state: TaskState,
}

/// `akoed`'s answer as ephor's conversations.
pub fn conversations(answer: MessagesAnswer) -> Vec<Conversation> {
    let precision = answer.precision;
    answer
        .units
        .into_iter()
        .map(|u| conversation(u, precision))
        .collect()
}

fn conversation(unit: UnitView, precision: TimePrecision) -> Conversation {
    let mut messages: Vec<Message> = unit.messages.into_iter().map(message).collect();
    unique_whens(&mut messages, precision);
    Conversation {
        id: unit.id.to_string(),
        title: unit.title,
        url: unit.url,
        updated_at: unit.updated_at,
        room: unit.room,
        reasons: unit.reasons,
        threads: vec![Thread {
            messages,
            reply: unit.reply,
        }],
    }
}

fn message(m: MessageView) -> Message {
    Message {
        author: m.author,
        mine: m.mine,
        when: m.when,
        text: m.text,
        attachments: m.attachments,
        reactions: m.reactions,
        task: m.task.map(|state| Task { state }),
        revision: m.revision,
        edited: m.edited,
        deleted: m.deleted,
        author_name: m.author_name,
    }
}

/// Tells apart two messages of one author at one instant by moving the later,
/// in native order, by the precision's smallest step (§AR-forge.2).
fn unique_whens(messages: &mut [Message], precision: TimePrecision) {
    let mut seen = HashSet::new();
    for m in messages {
        while !seen.insert((m.author.clone(), m.when)) {
            m.when = m.when.plus(precision.step());
        }
    }
}

#[cfg(test)]
mod tests;
