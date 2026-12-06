//! What the server's answers carry: the items of each untagged `FETCH`,
//! taken together per UID, a folder's attributes, and the text of a tagged
//! refusal as the server sent it (§AR-networks.4.1, §FS-interfaces.3.3.1).

use async_imap::imap_proto::{AttributeValue, MessageSection, NameAttribute, SectionPath};

use akoe_model::Timestamp;

/// What one `FETCH` answer carried.
#[derive(Debug, Clone, Default)]
pub(crate) struct Fetched {
    pub(crate) uid: u32,
    pub(crate) flags: Vec<String>,
    pub(crate) internal_date: Option<Timestamp>,
    pub(crate) size: Option<u32>,
    pub(crate) header: Option<Vec<u8>>,
    pub(crate) body: Option<Vec<u8>>,
}

/// The answers of one `UID FETCH` with one entry per UID, in the order the
/// UIDs first came. A server may send another session's change to a message
/// as an untagged `FETCH` of its own during the command (RFC 3501 7.4.2),
/// carrying only `FLAGS`, so each item is taken from whichever answer carries
/// it, and the flags from the last answer that carries any or nothing else.
pub(super) fn merge(fetched: Vec<Fetched>) -> Vec<Fetched> {
    let mut out: Vec<Fetched> = Vec::with_capacity(fetched.len());
    for f in fetched {
        let Some(m) = out.iter_mut().find(|m| m.uid == f.uid) else {
            out.push(f);
            continue;
        };
        let bare =
            f.header.is_none() && f.body.is_none() && f.internal_date.is_none() && f.size.is_none();
        if !f.flags.is_empty() || bare {
            m.flags = f.flags;
        }
        m.internal_date = m.internal_date.or(f.internal_date);
        m.size = m.size.or(f.size);
        m.header = m.header.take().or(f.header);
        m.body = m.body.take().or(f.body);
    }
    out
}

/// What one untagged `FETCH` answer carries, each item from its first
/// occurrence; `None` where it carries no UID.
pub(super) fn fetched(attributes: &[AttributeValue<'_>]) -> Option<Fetched> {
    let mut f = Fetched::default();
    let mut uid = None;
    for a in attributes {
        match a {
            AttributeValue::Uid(u) => uid = uid.or(Some(*u)),
            AttributeValue::Flags(flags) => f.flags.extend(flags.iter().map(|x| x.to_string())),
            AttributeValue::InternalDate(d) => {
                f.internal_date = f.internal_date.or_else(|| internal_date(d));
            }
            AttributeValue::Rfc822Size(n) => f.size = f.size.or(Some(*n)),
            AttributeValue::BodySection {
                section: Some(SectionPath::Full(MessageSection::Header)),
                data: Some(d),
                ..
            }
            | AttributeValue::Rfc822Header(Some(d)) => {
                f.header.get_or_insert_with(|| d.to_vec());
            }
            AttributeValue::BodySection {
                section: None,
                data: Some(d),
                ..
            }
            | AttributeValue::Rfc822(Some(d)) => {
                f.body.get_or_insert_with(|| d.to_vec());
            }
            _ => {}
        }
    }
    f.uid = uid?;
    Some(f)
}

/// An `INTERNALDATE`, such as `10-Nov-2026 09:14:03 +0000`, whose day a
/// server may pad with a space (RFC 3501 section 9); one outside the span the
/// record holds is read as its nearest end (§AR-networks.4.1).
fn internal_date(s: &str) -> Option<Timestamp> {
    let format = time::macros::format_description!(
        "[day]-[month repr:short case_sensitive:false]-[year] \
         [hour]:[minute]:[second] [offset_hour sign:mandatory][offset_minute]"
    );
    let (day, rest) = s.trim().split_once('-')?;
    let text = format!("{:0>2}-{rest}", day.trim());
    let at = time::OffsetDateTime::parse(&text, format).ok()?;
    Some(crate::headers::nearest_held(at.unix_timestamp_nanos()))
}

/// The text of a tagged answer after its status, its response code included,
/// as the server sent it, such as `[OVERQUOTA] Archive is over quota`
/// (§FS-interfaces.3.3.1); the status itself where nothing follows it.
pub(super) fn server_text(line: &[u8]) -> String {
    let line = String::from_utf8_lossy(line);
    let mut words = line.splitn(3, ' ').skip(1);
    let status = words.next().unwrap_or_default();
    let text: String = words
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    match text.trim() {
        "" => status.trim().to_owned(),
        t => t.to_owned(),
    }
}

/// A folder attribute as pairing reads it, in upper case, such as `\SENT`.
pub(super) fn attribute_text(a: &NameAttribute<'_>) -> String {
    match a {
        NameAttribute::NoInferiors => "\\NOINFERIORS".to_owned(),
        NameAttribute::NoSelect => "\\NOSELECT".to_owned(),
        NameAttribute::Marked => "\\MARKED".to_owned(),
        NameAttribute::Unmarked => "\\UNMARKED".to_owned(),
        NameAttribute::All => "\\ALL".to_owned(),
        NameAttribute::Archive => "\\ARCHIVE".to_owned(),
        NameAttribute::Drafts => "\\DRAFTS".to_owned(),
        NameAttribute::Flagged => "\\FLAGGED".to_owned(),
        NameAttribute::Junk => "\\JUNK".to_owned(),
        NameAttribute::Sent => "\\SENT".to_owned(),
        NameAttribute::Trash => "\\TRASH".to_owned(),
        NameAttribute::Extension(e) => e.to_ascii_uppercase(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_for_one_uid_are_merged_whichever_comes_first() {
        // §AR-networks.4: a flags-only answer neither hides a header nor a body.
        let full = Fetched {
            uid: 4012,
            flags: vec![],
            internal_date: Some("2026-11-10T09:14:03Z".parse().unwrap()),
            size: Some(900),
            header: Some(b"Subject: Crates\r\n".to_vec()),
            body: Some(b"Ten crates.".to_vec()),
        };
        let seen = Fetched {
            uid: 4012,
            flags: vec!["\\Seen".into()],
            ..Fetched::default()
        };
        let other = Fetched {
            uid: 4013,
            ..full.clone()
        };
        for answers in [
            vec![seen.clone(), full.clone(), other.clone()],
            vec![full.clone(), seen.clone(), other.clone()],
        ] {
            let m = merge(answers);
            assert_eq!(m.iter().map(|f| f.uid).collect::<Vec<_>>(), [4012, 4013]);
            assert_eq!(m[0].header, full.header);
            assert_eq!(m[0].body, full.body);
            assert_eq!(m[0].internal_date, full.internal_date);
            assert_eq!(m[0].size, Some(900));
            assert_eq!(m[0].flags, ["\\Seen"]);
        }
        // A later answer that clears every flag is the newest word on them.
        let unseen = Fetched {
            uid: 4012,
            ..Fetched::default()
        };
        let m = merge(vec![full.clone(), seen, unseen]);
        assert!(m[0].flags.is_empty());
    }

    #[test]
    fn a_refusal_keeps_the_servers_own_text() {
        // §FS-interfaces.3.3.1: the reason as the server sent it, code included.
        for (line, why) in [
            (
                &b"A7 NO [OVERQUOTA] Archive is over quota\r\n"[..],
                "[OVERQUOTA] Archive is over quota",
            ),
            (
                b"A7 NO [TRYCREATE] Mailbox doesn't exist\r\n",
                "[TRYCREATE] Mailbox doesn't exist",
            ),
            (b"A7 BAD Command Error. 12\r\n", "Command Error. 12"),
            (b"A7 BAD\r\n", "BAD"),
            (b"A7 NO full\x1b[2J box\r\n", "full[2J box"),
        ] {
            assert_eq!(server_text(line), why);
        }
    }

    #[test]
    fn internal_dates_read_with_either_day_padding() {
        // RFC 3501 section 9: a day is a space and a digit, or two digits.
        let at = |s: &str| internal_date(s).map(|t| t.to_string());
        let nov = Some("2026-11-10T09:14:03Z".to_owned());
        assert_eq!(at("10-Nov-2026 09:14:03 +0000"), nov);
        assert_eq!(at("10-nov-2026 10:14:03 +0100"), nov);
        let oct = Some("2026-10-02T09:00:05Z".to_owned());
        for s in [
            " 2-Oct-2026 09:00:05 +0000",
            "02-Oct-2026 09:00:05 +0000",
            "2-Oct-2026 11:00:05 +0200",
        ] {
            assert_eq!(at(s), oct, "{s:?}");
        }
        assert_eq!(at("yesterday"), None);
        // §AR-networks.4.1: outside the span the record holds, its nearest end.
        assert_eq!(
            at("01-Jan-1601 00:00:00 +0000").as_deref(),
            Some("1677-09-21T00:12:43.145224192Z")
        );
        assert_eq!(
            at("01-Jan-2300 00:00:00 +0000").as_deref(),
            Some("2262-04-11T23:47:16.854775807Z")
        );
    }
}
