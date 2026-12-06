//! The mail reader's `observe`: one connection per read, opened and closed
//! within the request, and the six steps of §AR-networks.4.
//!
//! 1. connect with verified TLS and log in (§FS-privacy.1);
//! 2. list each declared folder with `EXAMINE` and `UID SEARCH`, and every
//!    other scope's archive folder ([`list`]);
//! 3. fetch the headers of UIDs the index lacks with `BODY.PEEK` ([`list`]);
//! 4. thread by headers and select ([`plan`]);
//! 5. complete each selected thread that is not retired ([`complete`]);
//! 6. fetch those threads' bodies with `BODY.PEEK` into memory ([`report`]).
//!
//! Once they finish, it marks gone the messages whose last rows it dropped,
//! or a read before it that did not finish dropped, and the recorded
//! messages no search finds that it holds no row of, listing first every
//! declared folder its scope does not read ([`Read::mark_gone`]).
//!
//! Any step that does not finish fails the whole observation
//! (§FS-record.1.2). The reader never issues `STORE`, `APPEND`, `EXPUNGE`,
//! `MOVE` or `SELECT` while observing, and talks to the store only through
//! [`ReadCache`].

mod complete;
mod list;
mod plan;
mod report;

pub(crate) use report::author;

use std::collections::{BTreeMap, BTreeSet};

use akoe_model::diagnosis::CannotVouch;
use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::{MailScope, NetworkScope, Scope};
use akoe_model::{NativeId, Timestamp};
use akoe_net::cache::{CacheError, ReadCache};
use akoe_net::observation::{Observation, ReadFailure};

use crate::imap::{Imap, ImapError};
use crate::settings::{MailFolders, MailSettings};
use crate::thread::Threads;

/// What the listing of one folder found (§AR-networks.4 step 2).
#[derive(Debug, Clone)]
pub(crate) struct FolderRead {
    pub(crate) name: String,
    pub(crate) sent: bool,
    pub(crate) uidvalidity: u32,
    /// Whether the listing covered every UID, so the index is whole for it.
    pub(crate) complete: bool,
    pub(crate) listed: BTreeSet<u32>,
    /// The index rows held under the current UIDVALIDITY, by UID.
    pub(crate) index: BTreeMap<u32, MailIndexRow>,
}

/// One read in progress.
pub(crate) struct Read<'a> {
    pub(crate) imap: &'a mut Imap,
    pub(crate) cache: &'a mut dyn ReadCache,
    pub(crate) scope: &'a Scope,
    pub(crate) mail: &'a MailScope,
    /// The folders of the account's mail scopes: each scope lists every
    /// archive after its own folders (§AR-networks.4.1), and the rest too
    /// before it marks a message gone, so it marks only once it listed every
    /// one of them.
    pub(crate) account: &'a MailFolders,
    pub(crate) folders: Vec<FolderRead>,
    /// The rows of messages this read found on the server.
    pub(crate) present: BTreeMap<MailLocation, MailIndexRow>,
    /// The present messages the server received on or after the start date.
    pub(crate) on_or_after: BTreeSet<MailLocation>,
    pub(crate) threads: Threads,
    /// Akoe's own messages present only as a copy no owner's copy speaks
    /// for, such as a list's, which the read leaves out (§AR-networks.4.1).
    pub(crate) withheld: BTreeSet<NativeId>,
}

/// The threads step 4 chose, each named by one of its ids.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// Selected and not retired: completed and read whole.
    pub(crate) live: Vec<NativeId>,
    /// Selected, retired, and nothing inbound new: reported as found, unread.
    pub(crate) retired: Vec<NativeId>,
}

/// A failed step of folder `folder`, as the diagnosis names it.
pub(crate) fn unfinished(folder: &str) -> ReadFailure {
    ReadFailure::incomplete(format!("read of {folder}"))
}

/// A store the read could not go past: a refill the quota refused fails it
/// naming the quota, as the record's commit would (§FS-record.4.3.1), and
/// any other error as a read of the index that did not finish.
pub(crate) fn store_failed(e: CacheError) -> ReadFailure {
    match e {
        CacheError::QuotaFull { bytes } => ReadFailure {
            diagnosis: CannotVouch::QuotaFull { bytes },
        },
        CacheError::Store(_) => ReadFailure::incomplete("read of the mail index"),
    }
}

fn connect_failed(e: &ImapError) -> ReadFailure {
    ReadFailure::incomplete(match e {
        ImapError::Tls(_) => "a verified TLS connection to the IMAP server",
        ImapError::NoStartTls => "STARTTLS with the IMAP server",
        ImapError::Login => "login to the IMAP server",
        ImapError::Refused(_) | ImapError::Unfinished(_) => "the IMAP connection",
    })
}

/// Reads `scope` now (§AR-networks.4).
pub(crate) async fn observe(
    settings: &MailSettings,
    scope: &Scope,
    cache: &mut dyn ReadCache,
) -> Result<Observation, ReadFailure> {
    let NetworkScope::Mail(mail) = &scope.network else {
        return Err(ReadFailure::incomplete("read of a scope that is not mail"));
    };
    let mut imap = Imap::connect(settings)
        .await
        .map_err(|e| connect_failed(&e))?;
    let mut read = Read {
        imap: &mut imap,
        cache,
        scope,
        mail,
        account: &settings.folders,
        folders: Vec::new(),
        present: BTreeMap::new(),
        on_or_after: BTreeSet::new(),
        threads: Threads::default(),
        withheld: BTreeSet::new(),
    };
    let observation = read.run().await?;
    imap.logout().await;
    Ok(observation)
}

impl Read<'_> {
    async fn run(&mut self) -> Result<Observation, ReadFailure> {
        self.list().await?;
        let plan = self.plan()?;
        self.complete(&plan).await?;
        self.withhold()?;
        let bodies = self.bodies(&plan).await?;
        let observation = self.report(&plan, &bodies)?;
        self.mark_gone().await?;
        Ok(observation)
    }

    /// Marks gone, once the read finished, the messages whose rows it dropped,
    /// or a read before it that did not finish dropped, and that have none
    /// left in a declared folder, as a read of every folder of the account's
    /// mail scopes would (§AR-networks.4). It sweeps too: every recorded
    /// message whose id no search finds, a digest or 8-bit, that the server
    /// received and its sender dated in the days the listing covers and that
    /// no row in a declared folder locates is marked, so a deleted cache,
    /// which forgot its drop, leaves no reply refused for good where a read
    /// can prove the message gone (decided 2026-12-06). Where one has
    /// none left and the scope does not read every such folder, another
    /// scope's own `sent` or incoming folder, the read first lists the others
    /// as it lists its own: a message moved into one gets its row there and
    /// is not taken for gone, and one in none is marked, a digest or an 8-bit
    /// id too, which no header search finds (§AR-networks.4.1). A listing
    /// there that does not finish marks none and fails no answer of the
    /// scope's, and the drops stay for the next read that finishes (reading
    /// 2026-12-07).
    async fn mark_gone(&mut self) -> Result<(), ReadFailure> {
        let account = self.account;
        let declared = account.reading_order();
        let dropped = self.cache.mail_dropped().map_err(store_failed)?;
        let unlocated = self
            .cache
            .mail_unlocated(&declared, self.judged_since())
            .map_err(store_failed)?;
        if dropped.is_empty() && unlocated.is_empty() {
            return Ok(());
        }
        let rest: Vec<&str> = declared
            .iter()
            .copied()
            .filter(|f| self.folder(f).is_none())
            .collect();
        let unlisted = !unlocated.is_empty() || self.left_with_no_row(&dropped, &declared)?;
        if !rest.is_empty() && unlisted {
            for name in rest {
                if self.list_folder(name, account.is_sent(name)).await.is_err() {
                    return Ok(());
                }
            }
        }
        let judged: BTreeSet<NativeId> = dropped.into_iter().chain(unlocated).collect();
        self.cache
            .mark_mail_gone(&judged, &declared)
            .map_err(store_failed)
    }

    /// The first time a message must have been received and dated by its
    /// sender for the listing, made since the scope's start date, to hold a
    /// row of every copy of it wherever it is: a day past that date, since
    /// `UID SEARCH SINCE` reads the day of `INTERNALDATE` in the server's own
    /// time zone, and every copy of a message, the one the record read or
    /// another delivered days apart, reaches the server after the `Date` its
    /// sender wrote, give or take half a day; none where the scope has no
    /// start date and every UID is listed (§AR-networks.4).
    fn judged_since(&self) -> Option<Timestamp> {
        let start = self.scope.start_date?.0;
        let day = start.next_day().unwrap_or(start);
        Some(Timestamp::new(day.midnight().assume_utc()))
    }

    /// Whether a message of `dropped` has no row left in the folders
    /// `declared`, so only a mark can say it is gone.
    fn left_with_no_row(
        &mut self,
        dropped: &BTreeSet<NativeId>,
        declared: &[&str],
    ) -> Result<bool, ReadFailure> {
        for id in dropped {
            let rows = self.cache.mail_rows_of(id).map_err(store_failed)?;
            if !rows
                .iter()
                .any(|r| declared.contains(&r.location.folder.as_str()))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Drops the index row at `at`, of a message gone from its folder, which
    /// the cache keeps among those dropped; the message is marked gone only
    /// once a read finishes.
    pub(crate) fn drop_row(&mut self, at: &MailLocation) -> Result<(), ReadFailure> {
        self.cache.drop_mail_row(at).map_err(store_failed)
    }

    /// The listing of `name`, if the scope reads it.
    pub(crate) fn folder(&self, name: &str) -> Option<&FolderRead> {
        self.folders.iter().find(|f| f.name == name)
    }

    /// Opens `folder` with `EXAMINE` unless it is open, and fails the read if
    /// its UIDVALIDITY moved since the listing.
    pub(crate) async fn open(&mut self, folder: &str) -> Result<(), ReadFailure> {
        let expected = self.folder(folder).map(|f| f.uidvalidity);
        if self.imap.open().map(|(f, _)| f) == Some(folder) {
            return Ok(());
        }
        let v = self
            .imap
            .examine(folder)
            .await
            .map_err(|_| unfinished(folder))?;
        if expected.is_some_and(|e| e != v) {
            return Err(unfinished(folder));
        }
        Ok(())
    }
}
