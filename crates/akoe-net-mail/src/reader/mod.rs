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

use akoe_model::NativeId;
use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::{MailScope, NetworkScope, Scope};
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
    /// archive after its own folders (§AR-networks.4.1), and marks a message
    /// gone only where it listed every one of them.
    pub(crate) account: &'a MailFolders,
    pub(crate) folders: Vec<FolderRead>,
    /// The rows of messages this read found on the server.
    pub(crate) present: BTreeMap<MailLocation, MailIndexRow>,
    /// The present messages the server received on or after the start date.
    pub(crate) on_or_after: BTreeSet<MailLocation>,
    pub(crate) threads: Threads,
    /// The `Message-ID`s of the rows this read dropped, marked gone where no
    /// row is left once it finishes.
    pub(crate) dropped: BTreeSet<NativeId>,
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

/// A store the read could not go past.
pub(crate) fn store_failed(_: CacheError) -> ReadFailure {
    ReadFailure::incomplete("read of the mail index")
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
        dropped: BTreeSet::new(),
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
        // Only now is every declared folder listed, so a moved message has
        // its row again and is not taken for gone (§AR-networks.4).
        if self.listed_every_folder() {
            let declared = self.account.reading_order();
            self.cache
                .mark_mail_gone(&self.dropped, &declared)
                .map_err(store_failed)?;
        }
        Ok(observation)
    }

    /// Whether this read listed every folder of the account's mail scopes,
    /// another scope's own `sent` included. A scope reading fewer cannot know
    /// a message gone from a folder only another reads, so it marks none, and
    /// a reply's header search over every folder proves it gone or finds it
    /// (§AR-networks.4.1, §FS-record.7.3).
    fn listed_every_folder(&self) -> bool {
        let all = self.account.reading_order();
        all.into_iter().all(|f| self.folder(f).is_some())
    }

    /// Drops the index row at `at`, of the message `id`, gone from its
    /// folder; the message is marked gone only once the read finishes.
    pub(crate) fn drop_row(
        &mut self,
        at: &MailLocation,
        id: Option<&NativeId>,
    ) -> Result<(), ReadFailure> {
        self.cache.drop_mail_row(at).map_err(store_failed)?;
        self.dropped.extend(id.cloned());
        Ok(())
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
