//! Steps 2 and 3 of a read: each declared folder, the archive and every other
//! scope's archive included, is opened with `EXAMINE` and listed by `UID
//! SEARCH SINCE` the start date, or from its first UID where there is none,
//! and Sent, the scope's own and the account's, from its first UID for the
//! filtered scope; then the headers of every listed UID the index lacks are
//! fetched with `BODY.PEEK[HEADER.FIELDS (…)]` (§AR-networks.4).
//!
//! The listing reads the whole scope, never the unread flag or the server's
//! next UID, so it finds mail the owner read elsewhere while Akoe was down
//! (§FS-record.1.2).

use std::collections::{BTreeMap, BTreeSet};

use akoe_model::CalendarDate;
use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::scope::MailSelection;
use akoe_net::observation::ReadFailure;

use super::{FolderRead, Read, store_failed, unfinished};
use crate::headers;

/// How many UIDs one header fetch asks for.
const HEADER_CHUNK: usize = 200;

/// A date as IMAP's `SEARCH` spells it, such as `1-Oct-2026`.
pub(crate) fn imap_date(d: CalendarDate) -> String {
    let month = d.0.month().to_string();
    format!("{}-{}-{}", d.0.day(), &month[..3], d.0.year())
}

impl Read<'_> {
    /// The folders read, in order: incoming, the archive, every other mail
    /// scope's archive of the account, then Sent, the scope's own and the one
    /// Akoe files into. A thread settled under one scope and moved to another
    /// by its first label is so still read whole, and Akoe's own reply is read
    /// back by the scope holding its thread, whatever `sent` that scope
    /// declares (§AR-networks.4.1, §FS-interfaces.3.3, §FS-record.7.3).
    fn folder_order(&self) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = Vec::new();
        let m = self.mail;
        let archives = m.archive.iter().chain(&self.account.archives);
        let all = m.folders.iter().chain(archives).map(|f| (f, false));
        let sent = m.sent.iter().chain(&self.account.sent).map(|s| (s, true));
        for (f, sent) in all.chain(sent) {
            if !out.iter().any(|(n, _)| n == f) {
                out.push((f.clone(), sent));
            }
        }
        out
    }

    /// Lists every folder and refills the index (§AR-networks.4 steps 2–3).
    pub(crate) async fn list(&mut self) -> Result<(), ReadFailure> {
        for (name, sent) in self.folder_order() {
            self.list_folder(&name, sent).await?;
        }
        Ok(())
    }

    /// Lists folder `name`, a Sent folder where `sent`, and refills its index
    /// rows: since the scope's start date, or from the first UID where it has
    /// none and for the filtered scope's Sent, and only a listing from the
    /// first UID drops the row of a UID it lacks (§AR-networks.4 steps 2–3).
    pub(crate) async fn list_folder(&mut self, name: &str, sent: bool) -> Result<(), ReadFailure> {
        let start = self.scope.start_date;
        let filtered = self.mail.selection == MailSelection::Filtered;
        let fail = || unfinished(name);
        let v = self.imap.examine(name).await.map_err(|_| fail())?;
        self.cache
            .drop_stale_mail_rows(name, v)
            .map_err(store_failed)?;
        let complete = start.is_none() || (sent && filtered);
        let since = start.map(|d| format!("SINCE {}", imap_date(d)));
        let query = match (&since, complete) {
            (Some(q), false) => q.clone(),
            _ => "ALL".to_owned(),
        };
        let mut listed = self.imap.search(&query).await.map_err(|_| fail())?;
        let on_or_after = match (&since, complete) {
            (Some(q), true) => self.imap.search(q).await.map_err(|_| fail())?,
            _ => listed.clone(),
        };
        let index: BTreeMap<u32, MailIndexRow> = self
            .cache
            .mail_rows(name, v)
            .map_err(store_failed)?
            .into_iter()
            .map(|r| (r.location.uid, r))
            .collect();
        let missing: Vec<u32> = listed
            .iter()
            .copied()
            .filter(|u| !index.contains_key(u))
            .collect();
        self.folders.push(FolderRead {
            name: name.to_owned(),
            sent,
            uidvalidity: v,
            complete,
            listed: BTreeSet::new(),
            index,
        });
        let fetched = self.fetch_headers(name, &missing).await?;
        let gone: Vec<u32> = missing
            .iter()
            .copied()
            .filter(|u| !fetched.iter().any(|r| r.location.uid == *u))
            .collect();
        listed.retain(|u| !gone.contains(u));
        let f = self.folders.last_mut().expect("pushed above");
        f.listed = listed.clone();
        let rows: Vec<MailIndexRow> = f.index.values().cloned().collect();
        for row in rows {
            if listed.contains(&row.location.uid) {
                if on_or_after.contains(&row.location.uid) {
                    self.on_or_after.insert(row.location.clone());
                }
                self.present.insert(row.location.clone(), row);
            } else if complete {
                self.drop_row(&row.location, row.headers.message_id.as_ref())?;
            }
        }
        Ok(())
    }

    /// Fetches the headers of `uids` in the open folder `name`, records each
    /// row in the index, and returns the rows the server returned; a UID it
    /// returns nothing for is gone, which is no unfinished read.
    pub(crate) async fn fetch_headers(
        &mut self,
        name: &str,
        uids: &[u32],
    ) -> Result<Vec<MailIndexRow>, ReadFailure> {
        let Some(f) = self.folder(name) else {
            return Ok(Vec::new());
        };
        let (sent, v) = (f.sent, f.uidvalidity);
        let items = headers::fetch_items(sent);
        let mut out = Vec::new();
        for chunk in uids.chunks(HEADER_CHUNK) {
            let fetched = self
                .imap
                .fetch(chunk, &items)
                .await
                .map_err(|_| unfinished(name))?;
            let mut rows = Vec::with_capacity(fetched.len());
            for x in fetched {
                if x.header.is_none() && x.internal_date.is_none() {
                    // Flags alone, another session's change: no answer for it.
                    continue;
                }
                let (Some(bytes), Some(internal)) = (&x.header, x.internal_date) else {
                    return Err(unfinished(name));
                };
                let location = MailLocation {
                    folder: name.to_owned(),
                    uidvalidity: v,
                    uid: x.uid,
                };
                let parsed = headers::parse(bytes, sent);
                let size = x.size.unwrap_or(0);
                rows.push(headers::row(location, parsed, internal, size, x.flags));
            }
            // One commit per fetch, not per message (§FS-record.1.1).
            self.cache
                .put_mail_rows(rows.clone())
                .map_err(store_failed)?;
            out.extend(rows);
        }
        if let Some(f) = self.folders.iter_mut().find(|f| f.name == name) {
            for r in &out {
                f.index.insert(r.location.uid, r.clone());
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_dates_spell_the_day_unpadded() {
        // §AR-testing.3's example: UID SEARCH SINCE 1-Oct-2026.
        assert_eq!(imap_date("2026-10-01".parse().unwrap()), "1-Oct-2026");
        assert_eq!(imap_date("2026-11-15".parse().unwrap()), "15-Nov-2026");
    }
}
