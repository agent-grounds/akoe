//! Synthetic messages and venues for scripting the fake network: example.org
//! addresses and 1555 numbers, never anyone's real ones (§FS-privacy.3).
//!
//! Each builder panics on an id that does not parse, which in a test is the
//! fixture's own mistake.

use akoe_model::message::{Attachments, ObservedMessage};
use akoe_model::{NativeId, StreamId, Timestamp};
use akoe_net::observation::{ObservedConversation, RoomFact, Venue, VenueFact};

fn parse<T: std::str::FromStr>(what: &str, s: &str) -> T {
    s.parse()
        .unwrap_or_else(|_| panic!("fixture {what} {s:?} does not parse"))
}

/// A message from `author` at `sent_at` saying `words`, addressing no one,
/// with no files.
pub fn message(native_id: &str, author: &str, sent_at: Timestamp, words: &str) -> ObservedMessage {
    ObservedMessage {
        native_id: parse("native id", native_id),
        author: parse("author", author),
        author_name: None,
        sent_at,
        received_at: None,
        words: Some(words.to_owned()),
        attachments: Attachments::Known(Vec::new()),
        addressing: Default::default(),
        task: None,
        thread_mark: None,
        recipients: None,
    }
}

/// A generic mail thread named by these `Message-ID`s (§FS-names.2).
pub fn mail_thread(ids: &[&NativeId]) -> VenueFact {
    VenueFact {
        venue: Venue::MailThread,
        room: RoomFact::Direct,
        aliases: ids.iter().map(|id| (*id).clone()).collect(),
        name: None,
        link: None,
    }
}

/// A direct chat with no room, by its stream id (§FS-names.3.2).
pub fn direct(stream: &str) -> VenueFact {
    let id: StreamId = parse("stream", stream);
    VenueFact {
        venue: Venue::Stream { id },
        room: RoomFact::Direct,
        aliases: Vec::new(),
        name: None,
        link: None,
    }
}

/// A conversation a read found and selected, with no reactions, edits or
/// deletions.
pub fn conversation(venue: VenueFact, messages: Vec<ObservedMessage>) -> ObservedConversation {
    ObservedConversation {
        venue,
        selected: true,
        messages,
        reactions: Vec::new(),
        revisions: Vec::new(),
        tombstones: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builders_make_synthetic_facts() {
        let at: Timestamp = "2026-12-05T09:00:00Z".parse().unwrap();
        let m = message(
            "<a1@example.org>",
            "ana@example.org",
            at,
            "Is the order on its way?",
        );
        let thread = mail_thread(&[&m.native_id]);
        assert_eq!(thread.aliases, vec![m.native_id.clone()]);
        let chat = direct("15550142@s.whatsapp.net");
        assert!(matches!(chat.venue, Venue::Stream { .. }));
        assert_eq!(conversation(chat, vec![m]).messages.len(), 1);
    }
}
