//! A unit's title, from what the network says and nothing invented
//! (§FS-interfaces.3.4, §AR-forge.2).
//!
//! A mail thread's title is the subject of its current first message, read at
//! each refresh and never stored. A native chat thread's is its network name,
//! else the first line of its first message, or `[<attachment name>]` when
//! that message has no text. An episode's or exchange's is `<counterpart or
//! room name>: <first line>`, fixed when the unit opens; an edit of the message
//! it came from gives it the newest words, and a deletion the deletion text
//! (§FS-record.6.2), so no title keeps words the author replaced.

use akoe_model::message::{Attachments, MESSAGE_DELETED};

/// The title of a mail thread whose first message carries no subject
/// (§FS-interfaces.3.4.1).
pub const NO_SUBJECT: &str = "(no subject)";

/// A mail thread's title: the subject of its current first message.
pub fn mail(subject: Option<&str>) -> String {
    match subject.map(str::trim) {
        Some(s) if !s.is_empty() => s.to_owned(),
        _ => NO_SUBJECT.to_owned(),
    }
}

/// The words a title takes from a message: the first line of its text, or
/// `[<attachment name>]` when it has none (§FS-interfaces.3.4).
pub fn line(text: Option<&str>, attachments: &Attachments) -> String {
    let first = text
        .and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty()))
        .map(str::to_owned);
    match (first, attachments) {
        (Some(l), _) => l,
        (None, Attachments::Known(files)) if !files.is_empty() => format!("[{}]", files[0].name),
        (None, _) => String::new(),
    }
}

/// The words a deleted message gives a title: the network's deletion text, or
/// the neutral one (§FS-record.6.2).
pub fn deleted(deletion_text: Option<&str>) -> String {
    deletion_text.unwrap_or(MESSAGE_DELETED).to_owned()
}

/// An episode's or exchange's title, from its counterpart or room name and the
/// words of its opening message.
pub fn unit(prefix: &str, words: &str) -> String {
    if words.is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix}: {words}")
    }
}

/// A title rewritten when the message it came from is edited or deleted:
/// the part before the old words stays, the new words take their place.
pub fn rewrite(title: &str, old: &str, new: &str) -> String {
    if title == old {
        return new.to_owned();
    }
    let prefix = if old.is_empty() {
        Some(title)
    } else {
        title.strip_suffix(old).and_then(|p| p.strip_suffix(": "))
    };
    match prefix {
        Some(p) => unit(p, new),
        // Words that no longer match: the counterpart, fixed at the open, stays.
        None => title
            .split_once(": ")
            .map_or_else(|| title.to_owned(), |(p, _)| unit(p, new)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::message::Attachment;

    fn photo() -> Attachments {
        Attachments::Known(vec![Attachment {
            name: "photo".into(),
            media_type: Some("image/jpeg".into()),
            size: Some(1),
        }])
    }

    #[test]
    fn an_episode_takes_the_first_line_or_the_attachment() {
        // §FS-interfaces.3.4's example: Ana's uncaptioned photo.
        assert_eq!(unit("Ana", &line(None, &photo())), "Ana: [photo]");
        assert_eq!(
            unit("Ana", &line(Some("\n€100 for the lot?\nor more"), &photo())),
            "Ana: €100 for the lot?"
        );
    }

    #[test]
    fn an_edit_or_a_deletion_rewrites_only_the_words() {
        let t = "Ana: €100 for the lot?";
        assert_eq!(
            rewrite(t, "€100 for the lot?", "€1,000 for the lot?"),
            "Ana: €1,000 for the lot?"
        );
        assert_eq!(
            rewrite(t, "€100 for the lot?", &deleted(None)),
            "Ana: (message deleted)"
        );
    }

    #[test]
    fn a_mail_thread_without_a_subject_says_so() {
        // §FS-interfaces.3.4.1: trimmed, and `(no subject)` for none or only space.
        assert_eq!(mail(Some(" Order 12 ")), "Order 12");
        assert_eq!(mail(Some("")), NO_SUBJECT);
        assert_eq!(mail(Some(" \t ")), NO_SUBJECT);
        assert_eq!(mail(None), NO_SUBJECT);
    }
}
