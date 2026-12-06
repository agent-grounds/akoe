//! Generic mail threaded by `References` and `In-Reply-To`, never by subject
//! (§FS-names.2): a union of every id a message names with its own.
//!
//! The record's knowledge joins in too: the `Message-ID`s it holds for one
//! selected thread are one thread, even where this read found none of the
//! messages that tie them (§AR-networks.4 step 5).

use std::collections::BTreeMap;

use akoe_model::NativeId;
use akoe_model::mail::MailIndexRow;

use crate::headers::native_id;

/// The threads of one read, as sets of native ids.
#[derive(Debug, Default)]
pub(crate) struct Threads {
    index: BTreeMap<NativeId, usize>,
    ids: Vec<NativeId>,
    parent: Vec<usize>,
}

impl Threads {
    fn slot(&mut self, id: &NativeId) -> usize {
        if let Some(&i) = self.index.get(id) {
            return i;
        }
        let i = self.parent.len();
        self.index.insert(id.clone(), i);
        self.ids.push(id.clone());
        self.parent.push(i);
        i
    }

    fn find(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }

    /// Makes `a` and `b` one thread.
    pub(crate) fn link(&mut self, a: &NativeId, b: &NativeId) {
        let (a, b) = (self.slot(a), self.slot(b));
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[ra.max(rb)] = ra.min(rb);
        }
    }

    /// Adds `id` alone, if it is new.
    pub(crate) fn add(&mut self, id: &NativeId) {
        self.slot(id);
    }

    /// Threads a message with every id its headers name.
    pub(crate) fn add_row(&mut self, row: &MailIndexRow) {
        let own = native_id(row);
        self.add(&own);
        for named in row
            .headers
            .references
            .iter()
            .chain(&row.headers.in_reply_to)
        {
            self.link(&own, named);
        }
    }

    /// The thread `id` is in, if it is known.
    pub(crate) fn root(&mut self, id: &NativeId) -> Option<usize> {
        let i = *self.index.get(id)?;
        Some(self.find(i))
    }

    /// Every known id, in a fixed order.
    pub(crate) fn ids(&self) -> Vec<NativeId> {
        self.ids.clone()
    }

    /// The ids of the thread `root`.
    #[cfg(test)]
    pub(crate) fn members(&mut self, root: usize) -> Vec<NativeId> {
        let mine: Vec<usize> = (0..self.ids.len())
            .filter(|&i| self.find(i) == root)
            .collect();
        mine.into_iter().map(|i| self.ids[i].clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> NativeId {
        s.parse().unwrap()
    }

    #[test]
    fn a_reply_naming_only_its_parent_joins_its_thread() {
        // §FS-names.1.3's example: C cites only B; later B arrives citing A.
        let mut t = Threads::default();
        t.link(&id("<c@example.org>"), &id("<b@example.org>"));
        t.add(&id("<order@example.org>"));
        assert_ne!(
            t.root(&id("<c@example.org>")),
            t.root(&id("<order@example.org>"))
        );
        t.link(&id("<b@example.org>"), &id("<a@example.org>"));
        let root = t.root(&id("<a@example.org>")).unwrap();
        assert_eq!(t.root(&id("<c@example.org>")), Some(root));
        assert_eq!(t.members(root).len(), 3);
        assert_eq!(t.root(&id("<nobody@example.org>")), None);
    }
}
