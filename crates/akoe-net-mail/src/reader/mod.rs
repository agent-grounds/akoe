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

use std::collections::{BTreeMap, BTreeSet};

use akoe_model::NativeId;
use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::{MailScope, NetworkScope, Scope};
use akoe_net::cache::{CacheError, ReadCache};
use akoe_net::observation::{Observation, ReadFailure};

use crate::imap::{Imap, ImapError};
use crate::settings::MailSettings;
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
    /// Every archive folder of the account's mail scopes, which each scope
    /// lists after its own (§AR-networks.4.1).
    pub(crate) archives: &'a [String],
    pub(crate) folders: Vec<FolderRead>,
    /// The rows of messages this read found on the server.
    pub(crate) present: BTreeMap<MailLocation, MailIndexRow>,
    /// The present messages the server received on or after the start date.
    pub(crate) on_or_after: BTreeSet<MailLocation>,
    pub(crate) threads: Threads,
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
        archives: &settings.folders.archives,
        folders: Vec::new(),
        present: BTreeMap::new(),
        on_or_after: BTreeSet::new(),
        threads: Threads::default(),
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
        let bodies = self.bodies(&plan).await?;
        self.report(&plan, &bodies)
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
