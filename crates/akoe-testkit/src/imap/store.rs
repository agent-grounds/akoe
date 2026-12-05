//! The scripted IMAP peer's mailbox: folders with a UIDVALIDITY, and messages
//! with a UID, flags, an `INTERNALDATE` and their raw bytes (§AR-testing.3).
//!
//! A test reads the folders back to assert that a read changed no flag and
//! moved nothing (§FS-record.5).

use std::collections::BTreeSet;

use time::OffsetDateTime;

/// One message as the server stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMessage {
    /// Its UID in its folder.
    pub uid: u32,
    /// Its flags, such as `\Seen`.
    pub flags: BTreeSet<String>,
    /// When the server received it.
    pub internal_date: OffsetDateTime,
    /// The RFC 5322 bytes.
    pub raw: Vec<u8>,
    /// Its Gmail labels, set by `STORE +X-GM-LABELS` on a peer that is Gmail.
    pub labels: BTreeSet<String>,
}

/// One folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// Its name, such as `INBOX`.
    pub name: String,
    /// Its UIDVALIDITY.
    pub uidvalidity: u32,
    /// The UID the next message gets.
    pub uidnext: u32,
    /// Its messages, in UID order; a message's sequence number is its place.
    pub messages: Vec<StoredMessage>,
}

impl Folder {
    /// An empty folder.
    pub fn new(name: &str, uidvalidity: u32) -> Self {
        Self {
            name: name.to_owned(),
            uidvalidity,
            uidnext: 1,
            messages: Vec::new(),
        }
    }

    pub(crate) fn add(
        &mut self,
        raw: Vec<u8>,
        internal_date: OffsetDateTime,
        flags: BTreeSet<String>,
    ) -> u32 {
        let uid = self.uidnext;
        self.uidnext += 1;
        self.messages.push(StoredMessage {
            uid,
            flags,
            internal_date,
            raw,
            labels: BTreeSet::new(),
        });
        uid
    }

    /// The UIDs held, in order.
    pub fn uids(&self) -> Vec<u32> {
        self.messages.iter().map(|m| m.uid).collect()
    }

    /// The message with `uid`.
    pub fn get(&self, uid: u32) -> Option<&StoredMessage> {
        self.messages.iter().find(|m| m.uid == uid)
    }

    pub(crate) fn max_uid(&self) -> u32 {
        self.messages.last().map_or(0, |m| m.uid)
    }

    pub(crate) fn max_seq(&self) -> u32 {
        u32::try_from(self.messages.len()).unwrap_or(u32::MAX)
    }
}

/// The header block of `raw`, its blank line included, and the body.
pub(crate) fn split_header(raw: &[u8]) -> (&[u8], &[u8]) {
    if let Some(p) = find(raw, b"\r\n\r\n") {
        return raw.split_at(p + 4);
    }
    if let Some(p) = find(raw, b"\n\n") {
        return raw.split_at(p + 2);
    }
    (raw, &[])
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Each header field of `raw`: its name and its raw lines, folding and line
/// endings included.
pub(crate) fn header_fields(raw: &[u8]) -> Vec<(String, Vec<u8>)> {
    let (head, _) = split_header(raw);
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for line in head.split_inclusive(|b| *b == b'\n') {
        if line == b"\r\n" || line == b"\n" {
            break;
        }
        if matches!(line.first(), Some(b' ' | b'\t')) {
            if let Some(last) = out.last_mut() {
                last.1.extend_from_slice(line);
            }
            continue;
        }
        let name = line
            .iter()
            .position(|b| *b == b':')
            .map(|p| String::from_utf8_lossy(&line[..p]).trim().to_owned())
            .unwrap_or_default();
        out.push((name, line.to_vec()));
    }
    out
}

/// The unfolded values of the header `name`, ignoring case.
pub(crate) fn header_values(raw: &[u8], name: &str) -> Vec<String> {
    header_fields(raw)
        .into_iter()
        .filter(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, lines)| {
            let text = String::from_utf8_lossy(&lines).into_owned();
            let value = text.split_once(':').map_or("", |(_, v)| v);
            value.replace(['\r', '\n'], "").trim().to_owned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &[u8] = b"Message-ID: <a1@example.org>\r\nReferences: <r1@example.org>\r\n \
                          <r2@example.org>\r\nSubject: Order 12\r\n\r\nBody\r\n";

    #[test]
    fn headers_unfold_and_split_from_the_body() {
        let (head, body) = split_header(RAW);
        assert!(head.ends_with(b"\r\n\r\n"));
        assert_eq!(body, b"Body\r\n");
        assert_eq!(
            header_values(RAW, "references"),
            vec!["<r1@example.org> <r2@example.org>"]
        );
        assert_eq!(header_fields(RAW).len(), 3);
        assert!(header_values(RAW, "Cc").is_empty());
    }
}
