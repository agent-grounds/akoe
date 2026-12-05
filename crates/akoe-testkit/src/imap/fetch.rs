//! `FETCH` data items as the scripted IMAP peer reads and answers them: UID,
//! flags, `INTERNALDATE`, `RFC822.SIZE` and body sections, peeked or not
//! (§AR-testing.3, §AR-networks.4).
//!
//! A section fetched without `.PEEK` sets `\Seen` in a folder opened
//! read-write, as a real server does, which is what the reader's tests prove
//! never happens on an observe.

use time::OffsetDateTime;
use time::macros::format_description;

use super::store::{StoredMessage, header_fields, split_header};
use crate::proto::Arg;

/// One requested data item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    Uid,
    Flags,
    InternalDate,
    Size,
    /// `BODY[...]` or `BODY.PEEK[...]`; `RFC822` is `BODY[]`, `RFC822.HEADER`
    /// a peeked `BODY[HEADER]`.
    Body {
        peek: bool,
        section: Section,
        /// The name the answer carries, such as `BODY[HEADER.FIELDS (FROM)]`.
        answer_name: String,
    },
}

/// A body section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Section {
    Full,
    Header,
    Text,
    Fields { not: bool, names: Vec<String> },
}

/// Parses the items of a `FETCH`: a list, or one item or macro.
pub(crate) fn parse_items(arg: &Arg) -> Result<Vec<Item>, String> {
    let atoms: Vec<String> = match arg {
        Arg::List(items) => items.iter().filter_map(Arg::text).collect(),
        other => vec![other.text().ok_or("no fetch items")?],
    };
    let mut out = Vec::new();
    for atom in atoms {
        let upper = atom.to_ascii_uppercase();
        match upper.as_str() {
            "UID" => out.push(Item::Uid),
            "FLAGS" => out.push(Item::Flags),
            "INTERNALDATE" => out.push(Item::InternalDate),
            "RFC822.SIZE" => out.push(Item::Size),
            "FAST" | "ALL" | "FULL" => {
                out.extend([Item::Flags, Item::InternalDate, Item::Size]);
            }
            "RFC822" => out.push(body(false, Section::Full, "RFC822")),
            "RFC822.HEADER" => out.push(body(true, Section::Header, "RFC822.HEADER")),
            "RFC822.TEXT" => out.push(body(false, Section::Text, "RFC822.TEXT")),
            _ => out.push(parse_body(&atom)?),
        }
    }
    Ok(out)
}

fn body(peek: bool, section: Section, answer_name: &str) -> Item {
    Item::Body {
        peek,
        section,
        answer_name: answer_name.to_owned(),
    }
}

fn parse_body(atom: &str) -> Result<Item, String> {
    let upper = atom.to_ascii_uppercase();
    let (peek, rest) = if let Some(r) = upper.strip_prefix("BODY.PEEK[") {
        (true, r)
    } else if let Some(r) = upper.strip_prefix("BODY[") {
        (false, r)
    } else {
        return Err(format!("unsupported fetch item {atom}"));
    };
    let spec_upper = rest.strip_suffix(']').ok_or("an unclosed section")?;
    let start = atom.find('[').ok_or("no section")? + 1;
    let spec = &atom[start..start + spec_upper.len()];
    let section = if spec.is_empty() {
        Section::Full
    } else if spec_upper == "HEADER" {
        Section::Header
    } else if spec_upper == "TEXT" {
        Section::Text
    } else if let Some(list) = spec_upper
        .strip_prefix("HEADER.FIELDS.NOT ")
        .map(|l| (true, l))
        .or_else(|| {
            spec_upper
                .strip_prefix("HEADER.FIELDS ")
                .map(|l| (false, l))
        })
    {
        let (not, names) = list;
        let names = names
            .trim_matches(|c| c == '(' || c == ')')
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        Section::Fields { not, names }
    } else {
        return Err(format!("unsupported section {spec}"));
    };
    Ok(Item::Body {
        peek,
        section,
        answer_name: format!("BODY[{spec}]"),
    })
}

/// The bytes of a section of `raw`.
pub(crate) fn section_bytes(raw: &[u8], section: &Section) -> Vec<u8> {
    match section {
        Section::Full => raw.to_vec(),
        Section::Header => split_header(raw).0.to_vec(),
        Section::Text => split_header(raw).1.to_vec(),
        Section::Fields { not, names } => {
            let mut out = Vec::new();
            for (name, lines) in header_fields(raw) {
                let listed = names.iter().any(|n| n.eq_ignore_ascii_case(&name));
                if listed != *not {
                    out.extend_from_slice(&lines);
                }
            }
            out.extend_from_slice(b"\r\n");
            out
        }
    }
}

/// An `INTERNALDATE` as IMAP spells it, such as `05-Nov-2026 09:14:03 +0000`.
pub(crate) fn internal_date(t: OffsetDateTime) -> String {
    let fmt = format_description!("[day]-[month repr:short]-[year] [hour]:[minute]:[second]");
    let utc = t.to_offset(time::UtcOffset::UTC);
    format!("{} +0000", utc.format(&fmt).unwrap_or_default())
}

/// One `* n FETCH (...)` answer, and whether it marks the message seen.
pub(crate) fn render(
    seq: u32,
    msg: &StoredMessage,
    items: &[Item],
    by_uid: bool,
) -> (Vec<u8>, bool) {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    let mut marks_seen = false;
    if by_uid && !items.contains(&Item::Uid) {
        parts.push(format!("UID {}", msg.uid).into_bytes());
    }
    for item in items {
        match item {
            Item::Uid => parts.push(format!("UID {}", msg.uid).into_bytes()),
            Item::Flags => {
                let flags: Vec<&str> = msg.flags.iter().map(String::as_str).collect();
                parts.push(format!("FLAGS ({})", flags.join(" ")).into_bytes());
            }
            Item::InternalDate => {
                let d = internal_date(msg.internal_date);
                parts.push(format!("INTERNALDATE \"{d}\"").into_bytes());
            }
            Item::Size => parts.push(format!("RFC822.SIZE {}", msg.raw.len()).into_bytes()),
            Item::Body {
                peek,
                section,
                answer_name,
            } => {
                marks_seen |= !peek;
                let data = section_bytes(&msg.raw, section);
                let mut p = format!("{answer_name} {{{}}}\r\n", data.len()).into_bytes();
                p.extend_from_slice(&data);
                parts.push(p);
            }
        }
    }
    let mut out = format!("* {seq} FETCH (").into_bytes();
    out.extend_from_slice(&parts.join(&b' '));
    out.extend_from_slice(b")\r\n");
    (out, marks_seen)
}

/// Whether a logged `FETCH` line asks for message data without `.PEEK`, which
/// would set `\Seen`: `BODY[...]`, `RFC822` or `RFC822.TEXT`.
pub fn fetch_marks_seen(line: &str) -> bool {
    let upper = line.to_ascii_uppercase();
    if !(upper.starts_with("FETCH ") || upper.starts_with("UID FETCH ")) {
        return false;
    }
    upper.contains("BODY[")
        || upper
            .split([' ', '(', ')'])
            .any(|w| w == "RFC822" || w == "RFC822.TEXT")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn msg() -> StoredMessage {
        StoredMessage {
            uid: 4012,
            flags: BTreeSet::from(["\\Seen".to_owned()]),
            internal_date: time::macros::datetime!(2026-11-05 09:14:03 UTC),
            raw: b"From: Ana <ana@example.org>\r\nTo: owner@example.org\r\nSubject: Hi\r\n\r\nHello\r\n"
                .to_vec(),
            labels: BTreeSet::new(),
        }
    }

    #[test]
    fn header_fields_are_answered_under_the_name_asked() {
        let items = parse_items(&Arg::List(vec![
            Arg::Atom("UID".into()),
            Arg::Atom("INTERNALDATE".into()),
            Arg::Atom("BODY.PEEK[HEADER.FIELDS (FROM SUBJECT)]".into()),
        ]))
        .unwrap();
        let (out, seen) = render(3, &msg(), &items, true);
        let text = String::from_utf8(out).unwrap();
        assert!(!seen);
        assert!(
            text.starts_with("* 3 FETCH (UID 4012 INTERNALDATE \"05-Nov-2026 09:14:03 +0000\"")
        );
        assert!(text.contains("BODY[HEADER.FIELDS (FROM SUBJECT)] {44}\r\n"));
        assert!(!text.contains("To:"));
    }

    #[test]
    fn a_fetch_without_peek_marks_seen() {
        let items = parse_items(&Arg::Atom("BODY[]".into())).unwrap();
        assert!(render(1, &msg(), &items, true).1);
        assert!(fetch_marks_seen("UID FETCH 1 (BODY[])"));
        assert!(fetch_marks_seen("UID FETCH 1 RFC822"));
        assert!(!fetch_marks_seen(
            "UID FETCH 1 (UID RFC822.SIZE BODY.PEEK[])"
        ));
        assert!(!fetch_marks_seen("UID SEARCH ALL"));
    }
}
