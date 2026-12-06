//! A read cache held in memory, for tests of a reader without a store
//! (§AR-store.4, §AR-networks.2).
//!
//! Deleting it changes no answer, only the next read's cost, as with the
//! store's mail index; a test starts it empty or fills it.

use std::collections::{BTreeMap, BTreeSet};

use akoe_model::mail::{MailIndexRow, MailLocation, searchable};
use akoe_model::scope::ScopeVersion;
use akoe_model::{ConversationKey, NativeId, Timestamp};
use akoe_net::cache::{CacheError, LabelledThread, ReadCache, SelectedThread};

/// A [`ReadCache`] over plain collections.
#[derive(Debug, Clone, Default)]
pub struct MemoryCache {
    /// The mail index rows.
    pub rows: Vec<MailIndexRow>,
    /// Which conversation each native id is held under.
    pub conversations: Vec<(NativeId, ConversationKey)>,
    /// The threads marked selected, by the scope version they were selected under.
    pub selected: Vec<(ScopeVersion, SelectedThread)>,
    /// The threads in a label room.
    pub labelled: Vec<LabelledThread>,
    /// The addresses the owner has written to.
    pub written_to: BTreeSet<String>,
    /// The messages marked gone from every folder.
    pub gone: BTreeSet<NativeId>,
    /// The messages whose rows a read dropped, not yet settled by a mark.
    pub dropped: BTreeSet<NativeId>,
    /// The messages the record holds, each with when it was sent, as the
    /// record holds it, its `Date` or, with none, when the server received
    /// it, and when the server received it, where the record says.
    pub recorded: BTreeMap<NativeId, (Timestamp, Option<Timestamp>)>,
    /// The native ids of Akoe's own accepted messages no read has shown.
    pub own_unshown: BTreeSet<NativeId>,
}

impl ReadCache for MemoryCache {
    fn mail_rows(
        &mut self,
        folder: &str,
        uidvalidity: u32,
    ) -> Result<Vec<MailIndexRow>, CacheError> {
        Ok(self
            .rows
            .iter()
            .filter(|r| r.location.folder == folder && r.location.uidvalidity == uidvalidity)
            .cloned()
            .collect())
    }

    fn mail_rows_of(&mut self, id: &NativeId) -> Result<Vec<MailIndexRow>, CacheError> {
        Ok(self
            .rows
            .iter()
            .filter(|r| r.headers.message_id.as_ref() == Some(id))
            .cloned()
            .collect())
    }

    fn mail_rows_naming(&mut self, id: &NativeId) -> Result<Vec<MailIndexRow>, CacheError> {
        Ok(self
            .rows
            .iter()
            .filter(|r| r.headers.references.contains(id) || r.headers.in_reply_to.contains(id))
            .cloned()
            .collect())
    }

    fn put_mail_row(&mut self, row: MailIndexRow) -> Result<(), CacheError> {
        if let Some(id) = &row.headers.message_id {
            self.gone.remove(id);
        }
        self.rows.retain(|r| r.location != row.location);
        self.rows.push(row);
        Ok(())
    }

    fn drop_mail_row(&mut self, at: &MailLocation) -> Result<(), CacheError> {
        let row = self.rows.iter().find(|r| &r.location == at);
        self.dropped
            .extend(row.and_then(|r| r.headers.message_id.clone()));
        self.rows.retain(|r| &r.location != at);
        Ok(())
    }

    fn mail_dropped(&mut self) -> Result<BTreeSet<NativeId>, CacheError> {
        Ok(self.dropped.clone())
    }

    fn mail_unlocated(
        &mut self,
        declared: &[&str],
        since: Option<Timestamp>,
    ) -> Result<BTreeSet<NativeId>, CacheError> {
        let located = |id: &NativeId| {
            self.rows.iter().any(|r| {
                r.headers.message_id.as_ref() == Some(id)
                    && declared.contains(&r.location.folder.as_str())
            })
        };
        Ok(self
            .recorded
            .iter()
            .filter(|(id, (sent, received))| {
                // A mail with no `Date` is recorded as sent when it was received.
                let dated = |s| received.is_some_and(|r| r >= s && *sent >= s && *sent != r);
                !searchable(id)
                    && since.is_none_or(dated)
                    && !self.gone.contains(*id)
                    && !located(id)
            })
            .map(|(id, _)| id.clone())
            .collect())
    }

    fn mark_mail_gone(
        &mut self,
        ids: &BTreeSet<NativeId>,
        declared: &[&str],
    ) -> Result<(), CacheError> {
        for id in ids {
            let of = |r: &MailIndexRow| r.headers.message_id.as_ref() == Some(id);
            self.rows
                .retain(|r| !of(r) || declared.contains(&r.location.folder.as_str()));
            if !self.rows.iter().any(of) {
                self.gone.insert(id.clone());
            }
            self.dropped.remove(id);
        }
        Ok(())
    }

    fn drop_stale_mail_rows(&mut self, folder: &str, uidvalidity: u32) -> Result<(), CacheError> {
        self.rows
            .retain(|r| r.location.folder != folder || r.location.uidvalidity == uidvalidity);
        Ok(())
    }

    fn conversation_of(&mut self, id: &NativeId) -> Result<Option<ConversationKey>, CacheError> {
        Ok(self
            .conversations
            .iter()
            .find(|(n, _)| n == id)
            .map(|(_, k)| *k))
    }

    fn selected_threads(
        &mut self,
        version: ScopeVersion,
    ) -> Result<Vec<SelectedThread>, CacheError> {
        Ok(self
            .selected
            .iter()
            .filter(|(v, _)| *v == version)
            .map(|(_, t)| t.clone())
            .collect())
    }

    fn labelled_threads(&mut self) -> Result<Vec<LabelledThread>, CacheError> {
        Ok(self.labelled.clone())
    }

    fn written_to(&mut self) -> Result<BTreeSet<String>, CacheError> {
        Ok(self.written_to.clone())
    }

    fn own_unshown(&mut self) -> Result<BTreeSet<NativeId>, CacheError> {
        Ok(self.own_unshown.clone())
    }
}
