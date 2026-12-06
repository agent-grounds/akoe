//! The mail index row, the cache the mail reader, the reply renderer and settle
//! share through the store (§AR-store.4, §AR-networks.4).
//!
//! Deleting the index changes no answer but the store's size, which the
//! quota counts, and otherwise only the cost of the next read (§AR-store.4). Its
//! addresses are lower case and, like every address in the store, never reach
//! a log (§FS-privacy.2.3).

use serde::{Deserialize, Serialize};

use crate::ids::NativeId;
use crate::time::Timestamp;

/// The prefix of the native id Akoe gives a message with no `Message-ID`, a
/// digest of its headers, which no `Message-ID` spells (§AR-networks.4.1).
pub const DIGEST_PREFIX: &str = "akoe-digest:";

/// Whether a server search may name `id`: not a digest, and 7-bit, since an
/// IMAP quoted string carries nothing else and a server holding to that
/// refuses the search (§AR-networks.4.1). The store's sweep of the gone marks
/// judges exactly the ids this refuses (§AR-networks.4).
pub fn searchable(id: &NativeId) -> bool {
    !id.as_str().starts_with(DIGEST_PREFIX) && id.as_str().is_ascii()
}

/// Where a message sits on the server: a folder, its UIDVALIDITY and a UID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MailLocation {
    /// The folder, as the server names it.
    pub folder: String,
    /// The folder's UIDVALIDITY when the UID was read.
    pub uidvalidity: u32,
    /// The message's UID.
    pub uid: u32,
}

/// The headers a mail reply is rendered from: the newest message's, read from
/// the index or from an accepted operation's frozen bytes (§FS-sending.11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailHeaders {
    /// `Message-ID`, or Akoe's digest where it has none (§AR-networks.4).
    pub message_id: Option<NativeId>,
    /// `References`, in order.
    pub references: Vec<NativeId>,
    /// `In-Reply-To`.
    pub in_reply_to: Vec<NativeId>,
    /// `Subject`, decoded.
    pub subject: Option<String>,
    /// `From`, lower case.
    pub from: Vec<String>,
    /// `Reply-To`, lower case.
    pub reply_to: Vec<String>,
    /// `To`, lower case.
    pub to: Vec<String>,
    /// `Cc`, lower case.
    pub cc: Vec<String>,
}

/// One row of the mail index (§AR-store.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailIndexRow {
    /// Where the message is.
    pub location: MailLocation,
    /// Its threading and reply headers.
    pub headers: MailHeaders,
    /// `Bcc`, lower case, for a message in Sent.
    pub bcc: Vec<String>,
    /// Its `Date`, where it parsed.
    pub date: Option<Timestamp>,
    /// Its `INTERNALDATE`.
    pub internal_date: Timestamp,
    /// Its `RFC822.SIZE`.
    pub size: u32,
    /// Its flags, as the server reported them; never written by Akoe.
    pub flags: Vec<String>,
    /// Whether it carries a list or bulk header: `List-Id`, `List-Unsubscribe`
    /// or `Precedence: bulk` (§FS-record.7.2).
    pub bulk: bool,
    /// Its `List-Post` address, lower case, where it has one.
    pub list_post: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_names_no_digest_and_no_id_past_7_bit() {
        // §AR-networks.4.1: a digest and an 8-bit id are found only through the listing.
        let id = |s: &str| s.parse::<NativeId>().unwrap();
        assert!(searchable(&id("<a1@supplier.example.org>")));
        assert!(searchable(&id("<akoe-digest:1@example.org>")));
        assert!(!searchable(&id(
            "akoe-digest:00112233445566778899aabbccddeeff"
        )));
        assert!(!searchable(&id("<2@m\u{fc}nchen.example.org>")));
        assert!(!searchable(&id("<x\u{fffd}@example.org>")));
    }

    #[test]
    fn a_row_round_trips() {
        let row = MailIndexRow {
            location: MailLocation {
                folder: "INBOX".into(),
                uidvalidity: 7,
                uid: 4012,
            },
            headers: MailHeaders {
                message_id: Some("<a1@supplier.example.org>".parse().unwrap()),
                subject: Some("Order 12".into()),
                from: vec!["orders@supplier.example.org".into()],
                to: vec!["owner@example.org".into()],
                cc: vec!["sales@supplier.example.org".into()],
                ..MailHeaders::default()
            },
            bcc: vec![],
            date: Some("2026-10-07T09:14:00Z".parse().unwrap()),
            internal_date: "2026-10-07T09:14:03Z".parse().unwrap(),
            size: 2048,
            flags: vec!["\\Seen".into()],
            bulk: false,
            list_post: None,
        };
        let json = serde_json::to_string(&row).unwrap();
        assert_eq!(serde_json::from_str::<MailIndexRow>(&json).unwrap(), row);
    }
}
