//! What a reader may read and refill of the account's store during a read:
//! the mail index, which is cache, and the few record facts a read selects by
//! (§AR-store.4, §AR-networks.4).
//!
//! `akoe-store` depends on the model alone (§AR-crates.1), so the daemon
//! implements this trait over the store. Deleting the cache changes no answer,
//! only the next read's cost, so a reader treats a missing row as a row to
//! fetch, never as an absent message.

use std::collections::BTreeSet;

use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::ScopeVersion;
use akoe_model::{ConversationKey, NativeId, Timestamp};

/// A store error a read cannot go past; the read fails with it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CacheError {
    /// The store could not be read or written.
    #[error("the store could not be read: {0}")]
    Store(String),
    /// A refill would have taken the account's store past its quota, which
    /// measures the whole file, the cache included, so it was not made, and
    /// the read fails naming the quota (§AR-store.5.1, §FS-record.4.3.1).
    #[error("record quota {bytes} bytes reached")]
    QuotaFull {
        /// The declared quota.
        bytes: u64,
    },
}

/// A thread the record marks selected, with the native ids it holds for it,
/// from which a read completes it when its listing found none of its messages
/// (§AR-networks.4 step 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedThread {
    /// The conversation's key.
    pub conversation: ConversationKey,
    /// Every `Message-ID` the record holds for it.
    pub message_ids: Vec<NativeId>,
    /// Whether a person retired its unit.
    pub retired: bool,
}

/// A thread the record places in a mail label room, with the native ids it
/// holds for it: on an account split by label, the scope holding that room
/// is the one that selects it (§AR-networks.4 step 4, §FS-names.3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelledThread {
    /// The conversation's key.
    pub conversation: ConversationKey,
    /// The label of its room.
    pub label: String,
    /// Every `Message-ID` the record holds for it.
    pub message_ids: Vec<NativeId>,
}

/// A reader's window onto the account's store (§AR-networks.2).
pub trait ReadCache: Send {
    /// The index rows of `folder` under `uidvalidity`.
    fn mail_rows(
        &mut self,
        folder: &str,
        uidvalidity: u32,
    ) -> Result<Vec<MailIndexRow>, CacheError>;

    /// The index rows, in any folder, of the message `id`.
    fn mail_rows_of(&mut self, id: &NativeId) -> Result<Vec<MailIndexRow>, CacheError>;

    /// The index rows whose `References` or `In-Reply-To` names `id`.
    fn mail_rows_naming(&mut self, id: &NativeId) -> Result<Vec<MailIndexRow>, CacheError>;

    /// Adds or replaces the row at its location.
    fn put_mail_row(&mut self, row: MailIndexRow) -> Result<(), CacheError>;

    /// Adds or replaces each of the rows one header fetch returned. A store
    /// writes them together, so a cold read commits once per fetch rather
    /// than once per message (§FS-record.1.1); by default one by one.
    fn put_mail_rows(&mut self, rows: Vec<MailIndexRow>) -> Result<(), CacheError> {
        rows.into_iter().try_for_each(|r| self.put_mail_row(r))
    }

    /// Drops the row of a message gone from its folder, and keeps the
    /// message among those dropped in the same write (§AR-networks.4). It
    /// marks nothing gone: the message may have moved to a folder the read
    /// has not listed yet.
    fn drop_mail_row(&mut self, at: &MailLocation) -> Result<(), CacheError>;

    /// The messages whose rows a read dropped, this one or one before it that
    /// did not finish, and that no mark has settled since (§AR-networks.4).
    fn mail_dropped(&mut self) -> Result<BTreeSet<NativeId>, CacheError>;

    /// The messages the record holds whose ids no server search can name, a
    /// digest or an id past 7-bit, that the server received, and whose `Date`
    /// says were sent, at or after `since`, a mail with no `Date` never, or
    /// any where `since` is `None`, and that no row in the folders `declared`
    /// locates and no mark says gone. A read that finished listing every
    /// declared folder since `since` marks them gone: that listing holds a row
    /// of every copy there, each received after its sender dated it, so one
    /// with none left the server, also where the cache was deleted and forgot
    /// its drop (§AR-networks.4).
    fn mail_unlocated(
        &mut self,
        declared: &[&str],
        since: Option<Timestamp>,
    ) -> Result<BTreeSet<NativeId>, CacheError>;

    /// Settles each of `ids`, messages whose rows a read dropped or that
    /// [`ReadCache::mail_unlocated`] judged, once a read finished listing
    /// every declared folder: marks it known gone from each, `declared`,
    /// where none of its rows in them is left, and keeps it dropped no longer;
    /// its rows in any other folder, which no read lists, are dropped with
    /// the mark, and a store marks only a message it records. A read that
    /// does not finish settles nothing, as it may not have listed the folder
    /// a message moved to, and leaves the drop to the next (§AR-networks.4).
    fn mark_mail_gone(
        &mut self,
        ids: &BTreeSet<NativeId>,
        declared: &[&str],
    ) -> Result<(), CacheError>;

    /// Drops every row of `folder` held under another UIDVALIDITY.
    fn drop_stale_mail_rows(&mut self, folder: &str, uidvalidity: u32) -> Result<(), CacheError>;

    /// The conversation the record holds `id` under, retired ones included.
    fn conversation_of(&mut self, id: &NativeId) -> Result<Option<ConversationKey>, CacheError>;

    /// The threads the record marks selected under `version` (§AR-store.2).
    fn selected_threads(
        &mut self,
        version: ScopeVersion,
    ) -> Result<Vec<SelectedThread>, CacheError>;

    /// The threads the record places in a label room, whichever scope
    /// selected them (§AR-networks.4 step 4).
    fn labelled_threads(&mut self) -> Result<Vec<LabelledThread>, CacheError>;

    /// The addresses the owner has written to, lower case: the `To`, `Cc` and
    /// `Bcc` of every message in Sent, whatever its date, and the recipients
    /// of every operation recorded `accepted` (§FS-record.7.2, §AR-store.4).
    fn written_to(&mut self) -> Result<BTreeSet<String>, CacheError>;

    /// The native ids of Akoe's own messages no read has shown yet: the
    /// operations recorded `accepted` that no observed message is correlated
    /// with, which an answer shows from their frozen bytes. A list's copy of
    /// one never speaks for it (§AR-networks.4.1).
    fn own_unshown(&mut self) -> Result<BTreeSet<NativeId>, CacheError>;
}
