//! Step 4 of a read: the listed messages are threaded by their headers
//! (§FS-names.2), and the threads to report are chosen (§AR-networks.4).
//!
//! A thread is selected when one of its messages received on or after the
//! start date, from a sender the scope does not exclude, passes the scope's
//! filter or was sent by the owner (§FS-record.7, §FS-record.7.1). A thread
//! the record marks selected under the scope's current version stays selected
//! (§FS-record.7.2). A retired thread is read whole again only when an
//! inbound message the record does not hold joins it (§AR-store.2.1); the
//! person's retirements bound the cost of steps 5 and 6 (§FS-record.4.2).
//! On an account split by label, a read selects only among the threads its
//! scope holds: those in its label rooms, or those in none, as the record
//! places them (§AR-networks.4 step 4, §FS-names.3.3).

use std::collections::{BTreeMap, BTreeSet};

use akoe_model::NativeId;
use akoe_model::scope::LabelSelection;
use akoe_net::observation::ReadFailure;

use super::{Plan, Read, store_failed};
use crate::headers::native_id;
use crate::select::Filter;

impl Read<'_> {
    /// The people the owner has written to: the record's, and every recipient
    /// of a message this read found in Sent, whatever its date
    /// (§FS-record.7.2).
    fn written_to(&mut self) -> Result<BTreeSet<String>, ReadFailure> {
        let mut out = self.cache.written_to().map_err(store_failed)?;
        let sent: BTreeSet<&str> = self
            .folders
            .iter()
            .filter(|f| f.sent)
            .map(|f| f.name.as_str())
            .collect();
        for row in self.present.values() {
            if sent.contains(row.location.folder.as_str()) {
                let h = &row.headers;
                out.extend(h.to.iter().chain(&h.cc).chain(&row.bcc).cloned());
            }
        }
        Ok(out)
    }

    /// The scope's filter, with the owner's identities.
    pub(crate) fn filter(&mut self) -> Result<Filter, ReadFailure> {
        let owner: Vec<String> = self
            .scope
            .owner
            .iter()
            .map(|p| p.as_str().to_lowercase())
            .collect();
        let written = self.written_to()?;
        Ok(Filter::new(self.mail, &owner, written))
    }

    /// The label of each thread root the record places in a label room; none
    /// is needed where the scope holds every thread (§AR-networks.4 step 4).
    fn labels(&mut self) -> Result<BTreeMap<usize, String>, ReadFailure> {
        let mut out = BTreeMap::new();
        if self.mail.labels == LabelSelection::Any {
            return Ok(out);
        }
        for t in self.cache.labelled_threads().map_err(store_failed)? {
            for id in &t.message_ids {
                if let Some(root) = self.threads.root(id) {
                    out.insert(root, t.label.clone());
                }
            }
        }
        Ok(out)
    }

    /// Threads what was listed and chooses the threads to read whole.
    pub(crate) fn plan(&mut self) -> Result<Plan, ReadFailure> {
        let filter = self.filter()?;
        let rows: Vec<_> = self.present.values().cloned().collect();
        for row in &rows {
            self.threads.add_row(row);
        }
        let record = self
            .cache
            .selected_threads(self.scope.version)
            .map_err(store_failed)?;
        for t in &record {
            for pair in t.message_ids.windows(2) {
                self.threads.link(&pair[0], &pair[1]);
            }
            if let Some(first) = t.message_ids.first() {
                self.threads.add(first);
            }
        }
        let labels = self.labels()?;
        let mail = self.mail;
        let holds = |root: usize| match &mail.labels {
            LabelSelection::Any => true,
            LabelSelection::NoRoom => !labels.contains_key(&root),
            LabelSelection::Rooms(ls) => labels.get(&root).is_some_and(|l| ls.contains(l)),
        };
        let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, row) in rows.iter().enumerate() {
            let id = native_id(row);
            if let Some(r) = self.threads.root(&id) {
                members.entry(r).or_default().push(i);
            }
        }
        let mut live: BTreeMap<usize, NativeId> = BTreeMap::new();
        let mut retired: BTreeMap<usize, NativeId> = BTreeMap::new();
        for t in &record {
            let Some(first) = t.message_ids.first() else {
                continue;
            };
            let Some(root) = self.threads.root(first).filter(|&r| holds(r)) else {
                continue;
            };
            let held: BTreeSet<&NativeId> = t.message_ids.iter().collect();
            let inbound_new = members.get(&root).is_some_and(|m| {
                m.iter().any(|&i| {
                    let row = &rows[i];
                    !held.contains(&native_id(row)) && !filter.by_owner(row)
                })
            });
            if !t.retired || inbound_new {
                live.insert(root, first.clone());
            } else {
                retired.insert(root, first.clone());
            }
        }
        for row in &rows {
            if !self.on_or_after.contains(&row.location) || !filter.selects(row) {
                continue;
            }
            let id = native_id(row);
            if let Some(root) = self.threads.root(&id)
                && !retired.contains_key(&root)
                && holds(root)
            {
                live.entry(root).or_insert(id);
            }
        }
        retired.retain(|r, _| !live.contains_key(r));
        Ok(Plan {
            live: live.into_values().collect(),
            retired: retired.into_values().collect(),
        })
    }
}
