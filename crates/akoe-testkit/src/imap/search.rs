//! `SEARCH` keys as the scripted IMAP peer evaluates them: `ALL`, `SINCE`,
//! `BEFORE` and `ON` against `INTERNALDATE`, `HEADER`, `OR`, `NOT`, `UID`,
//! flags and parenthesized groups (§AR-testing.3, §AR-networks.4).

use time::{Date, Month};

use super::store::{StoredMessage, header_values};
use crate::proto::{Arg, SeqSet};

/// A parsed search key.
#[derive(Debug, Clone)]
pub(crate) enum Key {
    All,
    Since(Date),
    Before(Date),
    On(Date),
    Header(String, String),
    Or(Box<Key>, Box<Key>),
    Not(Box<Key>),
    And(Vec<Key>),
    Uid(SeqSet),
    Seq(SeqSet),
    Flag(String, bool),
}

/// Parses every key of a command; they all must hold.
pub(crate) fn parse(args: &[Arg]) -> Result<Key, String> {
    let mut i = 0;
    let mut keys = Vec::new();
    if args.first().map(Arg::upper).as_deref() == Some("CHARSET") {
        i = 2;
    }
    while i < args.len() {
        keys.push(one(args, &mut i)?);
    }
    Ok(Key::And(keys))
}

fn text(args: &[Arg], i: &mut usize) -> Result<String, String> {
    let t = args
        .get(*i)
        .and_then(Arg::text)
        .ok_or("a missing argument")?;
    *i += 1;
    Ok(t)
}

fn one(args: &[Arg], i: &mut usize) -> Result<Key, String> {
    let arg = args.get(*i).ok_or("a missing search key")?;
    *i += 1;
    if let Arg::List(inner) = arg {
        return parse(inner);
    }
    let word = arg.upper();
    let flag = |f: &str, set: bool| Ok(Key::Flag(f.to_owned(), set));
    match word.as_str() {
        "ALL" => Ok(Key::All),
        "SINCE" => Ok(Key::Since(date(&text(args, i)?)?)),
        "BEFORE" => Ok(Key::Before(date(&text(args, i)?)?)),
        "ON" => Ok(Key::On(date(&text(args, i)?)?)),
        "HEADER" => {
            let field = text(args, i)?;
            Ok(Key::Header(field, text(args, i)?))
        }
        "FROM" | "TO" | "CC" | "BCC" | "SUBJECT" => Ok(Key::Header(word, text(args, i)?)),
        "OR" => {
            let a = one(args, i)?;
            Ok(Key::Or(Box::new(a), Box::new(one(args, i)?)))
        }
        "NOT" => Ok(Key::Not(Box::new(one(args, i)?))),
        "UID" => Ok(Key::Uid(
            SeqSet::parse(&text(args, i)?).ok_or("a bad UID set")?,
        )),
        "SEEN" => flag("\\Seen", true),
        "UNSEEN" => flag("\\Seen", false),
        "DELETED" => flag("\\Deleted", true),
        "UNDELETED" => flag("\\Deleted", false),
        "FLAGGED" => flag("\\Flagged", true),
        "ANSWERED" => flag("\\Answered", true),
        _ => match SeqSet::parse(&word) {
            Some(s) => Ok(Key::Seq(s)),
            None => Err(format!("unsupported search key {word}")),
        },
    }
}

/// Parses an IMAP date, such as `1-Oct-2026`.
pub(crate) fn date(s: &str) -> Result<Date, String> {
    let bad = || format!("a bad date {s}");
    let mut parts = s.split('-');
    let day: u8 = parts.next().and_then(|d| d.parse().ok()).ok_or_else(bad)?;
    let month = parts.next().ok_or_else(bad)?;
    let year: i32 = parts.next().and_then(|y| y.parse().ok()).ok_or_else(bad)?;
    let month = (1..=12u8)
        .filter_map(|m| Month::try_from(m).ok())
        .find(|m| m.to_string()[..3].eq_ignore_ascii_case(month))
        .ok_or_else(bad)?;
    Date::from_calendar_date(year, month, day).map_err(|_| bad())
}

/// Whether `msg`, at sequence number `seq`, matches `key`.
pub(crate) fn matches(
    key: &Key,
    seq: u32,
    msg: &StoredMessage,
    max_uid: u32,
    max_seq: u32,
) -> bool {
    let day = msg.internal_date.date();
    match key {
        Key::All => true,
        Key::Since(d) => day >= *d,
        Key::Before(d) => day < *d,
        Key::On(d) => day == *d,
        Key::Header(field, needle) => {
            let needle = needle.to_lowercase();
            header_values(&msg.raw, field)
                .iter()
                .any(|v| v.to_lowercase().contains(&needle))
        }
        Key::Or(a, b) => {
            matches(a, seq, msg, max_uid, max_seq) || matches(b, seq, msg, max_uid, max_seq)
        }
        Key::Not(k) => !matches(k, seq, msg, max_uid, max_seq),
        Key::And(keys) => keys.iter().all(|k| matches(k, seq, msg, max_uid, max_seq)),
        Key::Uid(set) => set.contains(msg.uid, max_uid),
        Key::Seq(set) => set.contains(seq, max_seq),
        Key::Flag(f, set) => msg.flags.contains(f) == *set,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto;
    use std::collections::BTreeSet;

    fn msg(day: Date) -> StoredMessage {
        StoredMessage {
            uid: 7,
            flags: BTreeSet::new(),
            internal_date: day.with_hms(23, 59, 0).unwrap().assume_utc(),
            raw: b"Message-ID: <b2@example.org>\r\nIn-Reply-To: <a1@example.org>\r\n\r\nx".to_vec(),
            labels: BTreeSet::new(),
        }
    }

    fn eval(line: &str, m: &StoredMessage) -> bool {
        let key = parse(&proto::parse(line.as_bytes()).unwrap()).unwrap();
        matches(&key, 1, m, 7, 1)
    }

    #[test]
    fn since_reads_the_internal_date_and_header_reads_a_substring() {
        let m = msg(Date::from_calendar_date(2026, Month::October, 1).unwrap());
        assert!(eval("SINCE 1-Oct-2026", &m));
        assert!(!eval("SINCE 2-Oct-2026", &m));
        assert!(eval("HEADER Message-ID \"<b2@example.org>\"", &m));
        assert!(eval(
            "OR HEADER Message-ID \"<zz@example.org>\" HEADER In-Reply-To \"<a1@example.org>\"",
            &m
        ));
        assert!(eval("NOT HEADER References \"<a1@example.org>\"", &m));
        assert!(eval("UID 1:* UNSEEN", &m));
        assert!(eval("CHARSET UTF-8 ALL", &m));
    }
}
