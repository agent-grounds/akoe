//! Step 5 of a read: a selected thread is reported whole, so it is completed
//! with the messages it names in `References` and `In-Reply-To` and the
//! messages that name one of its ids, until it gains no message
//! (§AR-networks.4).
//!
//! They come from the mail index where it holds them, and otherwise by
//! `UID SEARCH HEADER` in each declared folder whose listing did not cover
//! every UID. The index is cache and may hold a message another client
//! expunged, so a message taken from it counts as present only where the
//! listing holds its UID, or where a `UID FETCH` of it returns it; one that
//! returns nothing is gone and its row is dropped (§AR-networks.4).

use std::collections::{BTreeMap, BTreeSet};

use akoe_model::NativeId;
use akoe_model::mail::MailIndexRow;
use akoe_net::observation::ReadFailure;

use super::{Plan, Read, store_failed, unfinished};
use crate::headers::searchable;
use crate::imap::quote_id;

/// How many ids one completion search names.
const SEARCH_CHUNK: usize = 8;

/// A search for every message whose `Message-ID`, `References` or
/// `In-Reply-To` names one of `ids`, as nested `OR`s; an id a quoted string
/// cannot carry is left out.
pub(crate) fn naming_query(ids: &[&NativeId]) -> String {
    let keys: Vec<String> = ids
        .iter()
        .filter_map(|id| quote_id(id))
        .flat_map(|q| {
            [
                format!("HEADER Message-ID {q}"),
                format!("HEADER References {q}"),
                format!("HEADER In-Reply-To {q}"),
            ]
        })
        .collect();
    let mut query = keys.last().cloned().unwrap_or_default();
    for k in keys.iter().rev().skip(1) {
        query = format!("OR {k} {query}");
    }
    query
}

impl Read<'_> {
    fn live_roots(&mut self, plan: &Plan) -> BTreeSet<usize> {
        plan.live
            .iter()
            .filter_map(|id| self.threads.root(id))
            .collect()
    }

    /// Completes every live thread of `plan` (§AR-networks.4 step 5).
    pub(crate) async fn complete(&mut self, plan: &Plan) -> Result<(), ReadFailure> {
        let mut searched: BTreeSet<NativeId> = BTreeSet::new();
        loop {
            let live = self.live_roots(plan);
            let frontier: Vec<NativeId> = self
                .threads
                .ids()
                .into_iter()
                .filter(|id| !searched.contains(id))
                .filter(|id| self.threads.root(id).is_some_and(|r| live.contains(&r)))
                .collect();
            if frontier.is_empty() {
                return Ok(());
            }
            searched.extend(frontier.iter().cloned());
            let mut gained = Vec::new();
            let mut verify = self.indexed(&frontier, &mut gained)?;
            self.search_folders(&frontier, &mut gained, &mut verify)
                .await?;
            self.verify(verify, &mut gained).await?;
            for row in &gained {
                self.threads.add_row(row);
            }
        }
    }

    /// Takes what the index holds of `ids`: rows already present are skipped,
    /// rows of a folder listed whole that the listing lacks are gone, and the
    /// rest wait for a `UID FETCH` to prove them.
    fn indexed(
        &mut self,
        ids: &[NativeId],
        gained: &mut Vec<MailIndexRow>,
    ) -> Result<BTreeMap<String, Vec<MailIndexRow>>, ReadFailure> {
        let mut verify: BTreeMap<String, Vec<MailIndexRow>> = BTreeMap::new();
        for id in ids {
            let mut rows = self.cache.mail_rows_of(id).map_err(store_failed)?;
            rows.extend(self.cache.mail_rows_naming(id).map_err(store_failed)?);
            for row in rows {
                let Some(f) = self.folder(&row.location.folder) else {
                    continue;
                };
                if row.location.uidvalidity != f.uidvalidity
                    || self.present.contains_key(&row.location)
                {
                    continue;
                }
                if f.listed.contains(&row.location.uid) {
                    self.present.insert(row.location.clone(), row.clone());
                    gained.push(row);
                } else if !f.complete {
                    let list = verify.entry(row.location.folder.clone()).or_default();
                    if !list.iter().any(|r| r.location == row.location) {
                        list.push(row);
                    }
                }
            }
        }
        Ok(verify)
    }

    /// Searches each folder not listed whole for messages naming `ids`.
    async fn search_folders(
        &mut self,
        ids: &[NativeId],
        gained: &mut Vec<MailIndexRow>,
        verify: &mut BTreeMap<String, Vec<MailIndexRow>>,
    ) -> Result<(), ReadFailure> {
        let searchable: Vec<&NativeId> = ids.iter().filter(|id| searchable(id)).collect();
        if searchable.is_empty() {
            return Ok(());
        }
        let partial: Vec<String> = self
            .folders
            .iter()
            .filter(|f| !f.complete)
            .map(|f| f.name.clone())
            .collect();
        for name in partial {
            self.open(&name).await?;
            let mut hits = BTreeSet::new();
            for chunk in searchable.chunks(SEARCH_CHUNK) {
                let found = self
                    .imap
                    .search(&naming_query(chunk))
                    .await
                    .map_err(|_| unfinished(&name))?;
                hits.extend(found);
            }
            let f = self.folder(&name).expect("a folder of the listing");
            let v = f.uidvalidity;
            let mut to_fetch = Vec::new();
            let mut known = Vec::new();
            for uid in hits {
                let present = self
                    .present
                    .keys()
                    .any(|l| l.folder == name && l.uidvalidity == v && l.uid == uid);
                if present {
                    continue;
                }
                match f.index.get(&uid) {
                    Some(row) => known.push(row.clone()),
                    None => to_fetch.push(uid),
                }
            }
            if let Some(list) = verify.get_mut(&name) {
                list.retain(|r| !known.iter().any(|k| k.location == r.location));
            }
            known.extend(self.fetch_headers(&name, &to_fetch).await?);
            for row in known {
                self.present.insert(row.location.clone(), row.clone());
                gained.push(row);
            }
        }
        Ok(())
    }

    /// Proves the index rows left by `UID FETCH`: a row the server returns is
    /// present, and a row it returns nothing for is gone and dropped.
    async fn verify(
        &mut self,
        verify: BTreeMap<String, Vec<MailIndexRow>>,
        gained: &mut Vec<MailIndexRow>,
    ) -> Result<(), ReadFailure> {
        for (name, rows) in verify {
            let rows: Vec<MailIndexRow> = rows
                .into_iter()
                .filter(|r| !self.present.contains_key(&r.location))
                .collect();
            if rows.is_empty() {
                continue;
            }
            self.open(&name).await?;
            let uids: Vec<u32> = rows.iter().map(|r| r.location.uid).collect();
            let returned: BTreeSet<u32> = self
                .imap
                .fetch(&uids, "(UID)")
                .await
                .map_err(|_| unfinished(&name))?
                .into_iter()
                .map(|x| x.uid)
                .collect();
            for row in rows {
                if returned.contains(&row.location.uid) {
                    self.present.insert(row.location.clone(), row.clone());
                    gained.push(row);
                } else {
                    self.cache
                        .drop_mail_row(&row.location)
                        .map_err(store_failed)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_search_names_every_id_three_ways() {
        let a: NativeId = "<a1@example.org>".parse().unwrap();
        let b: NativeId = "<b2@example.org>".parse().unwrap();
        assert_eq!(
            naming_query(&[&a]),
            "OR HEADER Message-ID \"<a1@example.org>\" OR HEADER References \
             \"<a1@example.org>\" HEADER In-Reply-To \"<a1@example.org>\""
        );
        assert_eq!(naming_query(&[&a, &b]).matches("OR ").count(), 5);
    }
}
