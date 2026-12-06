//! The mail adapter: IMAP read with `EXAMINE` and `BODY.PEEK`, SMTP submission
//! with no retry, settle by `MOVE` (§AR-networks.4, §AR-crates.1).
//!
//! It implements `akoe_net::{Reader, Sender, Settler}` on async-imap, lettre and
//! mail-parser over rustls with ring, and no library type crosses those traits
//! (§FS-interfaces.6). Its conformance run uses `akoe-testkit`'s scripted IMAP
//! and SMTP peers (§AR-testing.3). Every connection is TLS with the server's
//! certificate verified (§FS-privacy.1), and no log line carries content: a
//! line names counts and outcomes, never an address, subject, word, id or
//! token (§FS-privacy.2.3). [`pairing::verify`] is `akoe pair`'s check of
//! the app password and the folders it offers (§FS-privacy.1).

mod address;
mod body;
mod follow_up;
mod headers;
mod imap;
pub mod pairing;
mod peek;
mod reader;
mod render;
mod reply;
mod select;
pub mod settings;
mod settle;
mod smtp;
mod thread;
mod tls;

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use async_trait::async_trait;

use akoe_model::diagnosis::Refusal;
use akoe_model::mail::{MailHeaders, MailIndexRow};
use akoe_model::message::ObservedMessage;
use akoe_model::{NativeId, PersonId, Scope};
use akoe_net::adapter::{Adapter, AdapterSet, Reader, Sender, Settler};
use akoe_net::cache::ReadCache;
use akoe_net::facts::NetworkFacts;
use akoe_net::observation::{Observation, ReadFailure};
use akoe_net::send::{Admitted, Attempt, FollowUp, Frozen, Transient};
use akoe_net::settle::{Settle, ThreadRef};

pub use settings::{Endpoint, Login, MailFolders, MailSettings, Secret, Security, Server, Trust};

/// Akoe's own accepted mail as a read will report its Sent copy, which holds
/// its frozen bytes: its `when`, the `Date` it was rendered with, its words,
/// decoded as every read decodes them, and its subject, which titles a thread
/// it is first in (§AR-networks.4, §FS-interfaces.3.4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadBack {
    /// The `Date` header.
    pub when: akoe_model::Timestamp,
    /// The words.
    pub words: String,
    /// The `Subject` header.
    pub subject: Option<String>,
}

/// What a read will report of the frozen bytes `frozen` once their Sent copy
/// is read, so the message is reported the same before and after; none where
/// they are no mail with a readable `Date`.
pub fn read_back(frozen: &[u8]) -> Option<ReadBack> {
    let parsed = headers::parse(frozen, true);
    Some(ReadBack {
        when: parsed.date?,
        words: body::parse(frozen).words,
        subject: parsed.headers.subject,
    })
}

/// The copy of a message that speaks for it, as a read reports it, of its
/// `rows` in the folders the reads list, `folders`: its copy in a Sent folder
/// a scope reads, Sent or a scope's own `sent`, then one whose `From` is one
/// of `owner`'s identities, then the first in reading order, the incoming
/// folders as declared, the archives, then the Sent folders; none where no
/// row is in a folder read (§AR-networks.4.1, §FS-record.7.3).
pub fn speaking_copy<'a>(
    rows: &'a [MailIndexRow],
    folders: &MailFolders,
    owner: &[PersonId],
) -> Option<&'a MailIndexRow> {
    let owner: Vec<String> = owner.iter().map(|o| o.as_str().to_lowercase()).collect();
    let order = folders.reading_order();
    rows.iter()
        .filter_map(|r| {
            let folder = r.location.folder.as_str();
            let place = order.iter().position(|f| *f == folder)?;
            let in_sent = folders.is_sent(folder);
            Some((headers::own_rank(r, in_sent, &owner), place, r))
        })
        .min_by_key(|(rank, place, _)| (*rank, *place))
        .map(|(_, _, r)| r)
}

/// Whether a read reported `m` from the copy `row`: its author, its time and
/// its server's receipt are that copy's, as the read takes them
/// (§AR-networks.4.1). Copies that share all three are one delivery filed
/// twice, and read the same.
pub fn reported_from(row: &MailIndexRow, m: &ObservedMessage) -> bool {
    m.received_at == Some(row.internal_date)
        && m.sent_at == row.date.unwrap_or(row.internal_date)
        && m.author == reader::author(row)
}

/// What the adapter last learned of the server's `MOVE`: 0 while unknown.
#[derive(Debug, Default)]
struct MoveKnown(AtomicU8);

impl MoveKnown {
    const OFFERED: u8 = 1;
    const ABSENT: u8 = 2;

    fn learn(&self, offered: bool) {
        let v = if offered { Self::OFFERED } else { Self::ABSENT };
        self.0.store(v, Ordering::Relaxed);
    }

    /// Whether settle may be offered: not while the server is known to lack
    /// `MOVE` (§AR-networks.4).
    fn may_settle(&self) -> bool {
        self.0.load(Ordering::Relaxed) != Self::ABSENT
    }
}

#[derive(Debug)]
struct Shared {
    settings: MailSettings,
    moves: MoveKnown,
}

impl Shared {
    fn facts(&self) -> NetworkFacts {
        NetworkFacts::mail(self.moves.may_settle())
    }
}

/// The mail reader (§AR-networks.4).
#[derive(Debug, Clone)]
pub struct MailReader(Arc<Shared>);

/// The mail sender: render, one SMTP attempt, follow-ups (§AR-networks.4).
#[derive(Debug, Clone)]
pub struct MailSender(Arc<Shared>);

/// The mail settler: `UID MOVE` to the archive folder (§AR-networks.4).
#[derive(Debug, Clone)]
pub struct MailSettler(Arc<Shared>);

/// The three parts of one account's mail adapter, sharing its settings.
#[derive(Debug, Clone)]
pub struct MailAdapter {
    /// Reads at refresh.
    pub reader: MailReader,
    /// Sends.
    pub sender: MailSender,
    /// Settles.
    pub settler: MailSettler,
}

impl MailAdapter {
    /// The adapter of the account `settings` describes.
    pub fn new(settings: MailSettings) -> Self {
        let shared = Arc::new(Shared {
            settings,
            moves: MoveKnown::default(),
        });
        Self {
            reader: MailReader(shared.clone()),
            sender: MailSender(shared.clone()),
            settler: MailSettler(shared),
        }
    }

    /// The parts as the actor holds them: a reader, a sender and a settler,
    /// and no keeper (§AR-networks.1).
    pub fn into_set(self) -> AdapterSet {
        AdapterSet {
            reader: Some(Box::new(self.reader)),
            keeper: None,
            sender: Some(Box::new(self.sender)),
            settler: Some(Box::new(self.settler)),
        }
    }
}

impl Adapter for MailReader {
    fn facts(&self) -> NetworkFacts {
        self.0.facts()
    }
}

impl Adapter for MailSender {
    fn facts(&self) -> NetworkFacts {
        self.0.facts()
    }
}

impl Adapter for MailSettler {
    fn facts(&self) -> NetworkFacts {
        self.0.facts()
    }
}

#[async_trait]
impl Reader for MailReader {
    async fn observe(
        &mut self,
        scope: &Scope,
        cache: &mut dyn ReadCache,
    ) -> Result<Observation, ReadFailure> {
        let r = reader::observe(&self.0.settings, scope, cache).await;
        match &r {
            Ok(o) => tracing::info!(conversations = o.conversations.len(), "mail read finished"),
            Err(_) => tracing::warn!("mail read did not finish"),
        }
        r
    }
}

#[async_trait]
impl Sender for MailSender {
    fn render(&self, op: &Admitted) -> Result<Frozen, Refusal> {
        render::render(&self.0.settings, op)
    }

    async fn attempt(&mut self, frozen: &Frozen) -> Attempt {
        let a = smtp::attempt(&self.0.settings, frozen).await;
        tracing::info!(outcome = ?a.outcome(), "mail attempt finished");
        a
    }

    async fn follow_up(&mut self, follow_up: &FollowUp) -> Result<(), Transient> {
        let r = follow_up::run(&self.0.settings, follow_up).await;
        if r.is_err() {
            tracing::warn!("mail follow-up did not finish");
        }
        r
    }

    fn share(&self) -> Option<Box<dyn Sender>> {
        Some(Box::new(self.clone()))
    }

    async fn headers_of(&mut self, id: &NativeId) -> Result<Option<MailHeaders>, ReadFailure> {
        peek::headers(&self.0.settings, id).await
    }

    async fn words_of(&mut self, id: &NativeId) -> Option<String> {
        peek::words(&self.0.settings, id).await
    }
}

#[async_trait]
impl Settler for MailSettler {
    async fn settle(&mut self, thread: &ThreadRef) -> Settle {
        let s = settle::settle(&self.0.settings, &self.0.moves, thread).await;
        let outcome = match &s {
            Settle::Settled => "settled",
            Settle::Refused(_) => "refused",
            Settle::Failed(_) => "failed",
        };
        tracing::info!(outcome, "mail settle finished");
        s
    }
}

#[cfg(test)]
mod tests {
    use super::{MailFolders, read_back, speaking_copy};
    use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};

    #[test]
    fn read_back_gives_the_date_and_the_words_a_read_of_the_sent_copy_gives() {
        // §FS-interfaces.3.4.1: the words whole, line endings as sent; `when` its Date.
        let frozen = b"From: owner@example.org\r\nTo: orders@supplier.example.org\r\n\
            Date: Tue, 01 Dec 2026 10:00:07 +0000\r\nSubject: Re: Crates\r\n\
            Content-Type: text/plain; charset=utf-8\r\n\r\nTen crates.\r\nThe usual place.\r\n";
        let back = read_back(frozen).expect("a mail with a Date");
        assert_eq!(back.when.to_string(), "2026-12-01T10:00:07Z");
        assert_eq!(back.words, "Ten crates.\r\nThe usual place.\r\n");
        assert_eq!(read_back(b"not a mail"), None);
    }

    #[test]
    fn the_copy_that_speaks_is_sent_then_the_owners_then_the_first_in_reading_order() {
        // §AR-networks.4.1: "a copy in Sent, then one whose From is one of the owner's
        // identities, and only then the rest in reading order"; a folder no read lists
        // holds no copy that speaks.
        let row = |folder: &str, from: &str| MailIndexRow {
            location: MailLocation {
                folder: folder.into(),
                uidvalidity: 7,
                uid: 1,
            },
            headers: MailHeaders {
                from: vec![from.into()],
                ..MailHeaders::default()
            },
            bcc: Vec::new(),
            date: None,
            internal_date: "2026-12-01T09:00:00Z".parse().unwrap(),
            size: 1,
            flags: Vec::new(),
            bulk: false,
            list_post: None,
        };
        let folders = MailFolders {
            incoming: vec!["INBOX".into(), "Lists".into()],
            sent: Some("Sent".into()),
            other_sent: vec!["Sent/Sourcing".into()],
            archives: vec!["Archive".into()],
        };
        let owner = ["Owner@example.org".parse().unwrap()];
        let list = "growers@lists.example.org";
        let speaks = |rows: &[MailIndexRow]| {
            speaking_copy(rows, &folders, &owner).map(|r| r.location.folder.clone())
        };
        let sent = [row("Archive", list), row("INBOX", list), row("Sent", list)];
        assert_eq!(speaks(&sent).as_deref(), Some("Sent"));
        let own = [row("Archive", "owner@example.org"), row("INBOX", list)];
        assert_eq!(speaks(&own).as_deref(), Some("Archive"));
        // The index lists Archive first; a read lists INBOX, then Lists, first.
        let bo = [row("Archive", "bo@example.com"), row("Lists", list)];
        assert_eq!(speaks(&bo).as_deref(), Some("Lists"));
        let gone = [row("Old", "owner@example.org"), row("Archive", list)];
        assert_eq!(speaks(&gone).as_deref(), Some("Archive"));
        assert_eq!(speaks(&[row("Old", "owner@example.org")]), None);
        // §AR-networks.4.1: "A copy in a scope's own `sent` is a copy in Sent too".
        let filed = [row("INBOX", list), row("Sent/Sourcing", list)];
        assert_eq!(speaks(&filed).as_deref(), Some("Sent/Sourcing"));
    }
}
