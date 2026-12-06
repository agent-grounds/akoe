//! The headers the reader fetches with `BODY.PEEK[HEADER.FIELDS (…)]`, parsed
//! with mail-parser into a mail index row, and the native id of a message
//! with no `Message-ID` (§AR-networks.4, §AR-store.4).
//!
//! Addresses are kept in lower case, a quoted local part with its quotes
//! ([`addr_specs`]). A message with no usable `Message-ID`
//! gets a digest of its `Date`, `From`, `To`, `Cc`, `Subject` and
//! `RFC822.SIZE`, which moving it between folders does not change. A `Date`
//! the record cannot hold is one that cannot be read (§AR-networks.4.1).

use mail_parser::{Address, HeaderValue, MessageParser};
use sha2::{Digest, Sha256};

use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};
use akoe_model::{NativeId, Timestamp};

/// The fields threading and the scope's filter read (§AR-networks.4 step 3).
const FIELDS: &str = "MESSAGE-ID REFERENCES IN-REPLY-TO DATE SUBJECT FROM REPLY-TO TO CC \
                      LIST-ID LIST-UNSUBSCRIBE PRECEDENCE LIST-POST";

/// The prefix of a digest native id, which no `Message-ID` spells.
pub(crate) const DIGEST_PREFIX: &str = "akoe-digest:";

/// The `FETCH` items of a header fetch; `Bcc` only for a message in Sent.
pub(crate) fn fetch_items(sent: bool) -> String {
    let bcc = if sent { " BCC" } else { "" };
    format!("(UID FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS ({FIELDS}{bcc})])")
}

/// The nanoseconds since the Unix epoch a time the record holds is written as:
/// a 64-bit count, from 1677-09-21 to 2262-04-11 (§AR-store.2).
const HELD: std::ops::RangeInclusive<i128> = (i64::MIN as i128)..=(i64::MAX as i128);

/// The time `nanos` after the Unix epoch, or none where the record cannot
/// hold it, as for a `Date` that cannot be read (§AR-networks.4.1).
pub(crate) fn held(nanos: i128) -> Option<Timestamp> {
    HELD.contains(&nanos)
        .then(|| Timestamp::from_unix_nanos(nanos))
        .flatten()
}

/// The time the record holds nearest to `nanos` after the Unix epoch, for an
/// `INTERNALDATE` outside the span (§AR-networks.4.1).
pub(crate) fn nearest_held(nanos: i128) -> Timestamp {
    let n = nanos.clamp(*HELD.start(), *HELD.end());
    Timestamp::from_unix_nanos(n).expect("a 64-bit count of nanoseconds is a time")
}

/// Whether `id` is a digest Akoe made, which no server search can find.
pub(crate) fn is_digest(id: &NativeId) -> bool {
    id.as_str().starts_with(DIGEST_PREFIX)
}

/// Whether a server search may name `id`: not a digest, and 7-bit, since a
/// quoted string carries nothing else and a server holding to that refuses
/// the search (§AR-networks.4.1). A reply's `In-Reply-To` and `References`
/// carry the same ids: lettre writes an 8-bit one as an encoded word.
pub(crate) fn searchable(id: &NativeId) -> bool {
    !is_digest(id) && id.as_str().is_ascii()
}

/// How far one copy of a message speaks for it: 0 for its copy in Sent, 1 for
/// one whose `From` is one of `owner`'s identities, written in lower case, 2
/// for any other, such as a list's copy of the owner's post under the same
/// `Message-ID` with its `From` rewritten (§AR-networks.4.1).
pub(crate) fn own_rank(row: &MailIndexRow, in_sent: bool, owner: &[String]) -> u8 {
    if in_sent {
        0
    } else if row.headers.from.iter().any(|f| owner.contains(f)) {
        1
    } else {
        2
    }
}

/// The addr-spec of each mailbox in `a`, as written. mail-parser reads a
/// bare quoted local part, `"john doe"@example.org`, as a display name and
/// `@example.org`, so where the field `raw` holds the quoted form, the local
/// part is put back (§AR-networks.4.1).
pub(crate) fn addr_specs(a: Option<&Address<'_>>, raw: Option<&str>) -> Vec<String> {
    let unfolded: String = raw.unwrap_or_default().replace(['\r', '\n'], "");
    let Some(a) = a else {
        return Vec::new();
    };
    a.iter()
        .filter_map(|x| {
            let address = x.address()?;
            let quoted = x
                .name()
                .filter(|_| address.starts_with('@'))
                .map(|n| {
                    format!(
                        "\"{}\"{address}",
                        n.replace('\\', "\\\\").replace('"', "\\\"")
                    )
                })
                .filter(|q| unfolded.contains(q.as_str()));
            Some(quoted.unwrap_or_else(|| address.to_owned()))
        })
        .collect()
}

fn addresses(a: Option<&Address<'_>>, raw: Option<&str>) -> Vec<String> {
    addr_specs(a, raw)
        .iter()
        .map(|s| s.to_lowercase())
        .collect()
}

/// A `Message-ID` as a native id: `<id>`, or none where it is unusable.
pub(crate) fn msg_id(raw: &str) -> Option<NativeId> {
    let bare = raw.trim().trim_start_matches('<').trim_end_matches('>');
    if bare.is_empty() {
        return None;
    }
    format!("<{bare}>").parse().ok()
}

fn id_list(v: &HeaderValue<'_>) -> Vec<NativeId> {
    match v {
        HeaderValue::Text(t) => msg_id(t).into_iter().collect(),
        HeaderValue::TextList(l) => l.iter().filter_map(|t| msg_id(t)).collect(),
        _ => Vec::new(),
    }
}

/// The address a `List-Post` header names, such as
/// `<mailto:list@example.org>`, in lower case.
fn list_post(raw: Option<&str>) -> Option<String> {
    let raw = raw?.to_lowercase();
    let start = raw.find("mailto:")? + "mailto:".len();
    let rest = &raw[start..];
    let end = rest.find(['>', '?', ',', ' ']).unwrap_or(rest.len());
    let addr = rest[..end].trim();
    (!addr.is_empty()).then(|| addr.to_owned())
}

/// What one header fetch says of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub(crate) headers: MailHeaders,
    pub(crate) bcc: Vec<String>,
    pub(crate) date: Option<Timestamp>,
    pub(crate) bulk: bool,
    pub(crate) list_post: Option<String>,
}

/// Parses fetched header fields; `Bcc` is kept only for a message in Sent.
pub(crate) fn parse(bytes: &[u8], sent: bool) -> Parsed {
    let empty = Parsed {
        headers: MailHeaders::default(),
        bcc: Vec::new(),
        date: None,
        bulk: false,
        list_post: None,
    };
    let Some(m) = MessageParser::default().parse(bytes) else {
        return empty;
    };
    let date = m
        .date()
        .filter(|d| d.is_valid())
        .and_then(|d| held(i128::from(d.to_timestamp()) * 1_000_000_000));
    let precedence = m.header_raw("Precedence").unwrap_or_default();
    let bulk = m.header_raw("List-Id").is_some()
        || m.header_raw("List-Unsubscribe").is_some()
        || precedence.trim().eq_ignore_ascii_case("bulk");
    Parsed {
        headers: MailHeaders {
            message_id: m.message_id().and_then(msg_id),
            references: id_list(m.references()),
            in_reply_to: id_list(m.in_reply_to()),
            subject: m.subject().map(str::to_owned),
            from: addresses(m.from(), m.header_raw("From")),
            reply_to: addresses(m.reply_to(), m.header_raw("Reply-To")),
            to: addresses(m.to(), m.header_raw("To")),
            cc: addresses(m.cc(), m.header_raw("Cc")),
        },
        bcc: if sent {
            addresses(m.bcc(), m.header_raw("Bcc"))
        } else {
            Vec::new()
        },
        date,
        bulk,
        list_post: list_post(m.header_raw("List-Post")),
    }
}

/// The digest native id of a message with no `Message-ID` (§AR-networks.4).
pub(crate) fn digest(p: &Parsed, size: u32) -> NativeId {
    let mut h = Sha256::new();
    let date = p.date.map(|d| d.to_string()).unwrap_or_default();
    let fields = [
        date,
        p.headers.from.join(","),
        p.headers.to.join(","),
        p.headers.cc.join(","),
        p.headers.subject.clone().unwrap_or_default(),
        size.to_string(),
    ];
    for f in fields {
        h.update((f.len() as u64).to_be_bytes());
        h.update(f.as_bytes());
    }
    let hex: String = h.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{DIGEST_PREFIX}{hex}")
        .parse()
        .expect("a digest is a valid native id")
}

/// The index row of a fetched message; a missing `Message-ID` is filled with
/// the digest.
pub(crate) fn row(
    location: MailLocation,
    mut p: Parsed,
    internal_date: Timestamp,
    size: u32,
    flags: Vec<String>,
) -> MailIndexRow {
    if p.headers.message_id.is_none() {
        p.headers.message_id = Some(digest(&p, size));
    }
    MailIndexRow {
        location,
        headers: p.headers,
        bcc: p.bcc,
        date: p.date,
        internal_date,
        size,
        flags,
        bulk: p.bulk,
        list_post: p.list_post,
    }
}

/// A row's native id: its `Message-ID`, or its digest.
pub(crate) fn native_id(row: &MailIndexRow) -> NativeId {
    match &row.headers.message_id {
        Some(id) => id.clone(),
        None => {
            let p = Parsed {
                headers: row.headers.clone(),
                bcc: Vec::new(),
                date: row.date,
                bulk: row.bulk,
                list_post: None,
            };
            digest(&p, row.size)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &[u8] = b"Message-ID: <b2@supplier.example.org>\r\n\
        In-Reply-To: <a1@example.org>\r\n\
        References: <a0@example.org> <a1@example.org>\r\n\
        Date: Tue, 10 Nov 2026 09:14:00 +0100\r\n\
        Subject: Re: Order 12\r\n\
        From: Bo <Bo@Supplier.Example.org>\r\n\
        To: owner@example.org\r\n\
        Cc: Cy <cy@example.org>, sales@supplier.example.org\r\n\
        List-Post: <mailto:Suppliers@lists.example.org>\r\n\
        Bcc: hidden@example.org\r\n\r\n";

    #[test]
    fn headers_parse_into_lower_case_ids_and_addresses() {
        let p = parse(HEAD, false);
        assert_eq!(
            p.headers.message_id.unwrap().as_str(),
            "<b2@supplier.example.org>"
        );
        assert_eq!(p.headers.references.len(), 2);
        assert_eq!(p.headers.in_reply_to[0].as_str(), "<a1@example.org>");
        assert_eq!(p.headers.from, vec!["bo@supplier.example.org"]);
        assert_eq!(
            p.headers.cc,
            vec!["cy@example.org", "sales@supplier.example.org"]
        );
        assert_eq!(p.date.unwrap().to_string(), "2026-11-10T08:14:00Z");
        assert_eq!(p.list_post.as_deref(), Some("suppliers@lists.example.org"));
        assert!(!p.bulk);
        assert!(p.bcc.is_empty());
        assert_eq!(parse(HEAD, true).bcc, vec!["hidden@example.org"]);
    }

    #[test]
    fn a_quoted_local_part_keeps_its_quotes() {
        // §AR-networks.4.1: mail-parser alone reads `"sales"@x` as `@x`.
        let head = b"From: \"bo smith\"@supplier.example.org\r\n\
            Cc: \"Sales\"@Supplier.example.org, Dee <\"dee smith\"@supplier.example.org>,\r\n \
            \"a\\\"b\"@example.org, cy@example.org, \"Sales\" <@example.org>\r\n\r\n";
        let p = parse(head, false);
        assert_eq!(p.headers.from, ["\"bo smith\"@supplier.example.org"]);
        assert_eq!(
            p.headers.cc,
            [
                "\"sales\"@supplier.example.org",
                "\"dee smith\"@supplier.example.org",
                "\"a\\\"b\"@example.org",
                "cy@example.org",
                "@example.org",
            ]
        );
    }

    #[test]
    fn a_date_the_record_cannot_hold_is_read_as_missing() {
        // §AR-networks.4.1: a time past 2262-04-11 is no 64-bit count of nanoseconds.
        for (date, held) in [
            ("Mon, 1 Jan 2300 00:00:00 +0000", None),
            (
                "Fri, 11 Apr 2262 00:00:00 +0000",
                Some("2262-04-11T00:00:00Z"),
            ),
        ] {
            let p = parse(format!("Date: {date}\r\n\r\n").as_bytes(), false);
            assert_eq!(p.date.map(|d| d.to_string()).as_deref(), held, "{date}");
        }
        assert_eq!(
            nearest_held(-12_000_000_000_000_000_000).to_string(),
            "1677-09-21T00:12:43.145224192Z"
        );
    }

    #[test]
    fn a_message_without_an_id_gets_a_digest_that_moving_keeps() {
        let p = parse(
            b"From: ana@example.org\r\nSubject: Hi\r\nList-Id: <x.example.org>\r\n\r\n",
            false,
        );
        assert!(p.bulk);
        let at = |folder: &str, uid| MailLocation {
            folder: folder.into(),
            uidvalidity: 1,
            uid,
        };
        let t: Timestamp = "2026-11-05T09:00:00Z".parse().unwrap();
        let a = row(at("INBOX", 3), p.clone(), t, 120, vec![]);
        let b = row(at("Archive", 9), p, t, 120, vec![]);
        let id = a.headers.message_id.clone().unwrap();
        assert!(is_digest(&id));
        assert_eq!(b.headers.message_id, Some(id.clone()));
        assert_eq!(native_id(&a), id);
        assert!(fetch_items(true).ends_with(" BCC)])"));
    }
}
