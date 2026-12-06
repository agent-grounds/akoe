//! Step 6 of a read and its answer: the bodies of the selected threads'
//! messages are fetched with `BODY.PEEK[]` into memory for this answer only,
//! and every thread to record or report becomes an observed conversation
//! (§AR-networks.4, §FS-record.1.1).
//!
//! A mail answer reports only the members this read found on the server; a
//! thread with none is not reported, and its record stays (§FS-record.6.3).
//! Each message is reported the same way on every read: its time is its
//! `Date`, or its `INTERNALDATE` where that is missing, and a thread's
//! members are ordered by `INTERNALDATE`, ties by native id
//! (§FS-interfaces.3.4). A message held more than once is reported from one
//! copy, the owner's own first: its copy in Sent, else one whose `From` is one
//! of the owner's identities, so a list's copy of the owner's post, sent back
//! under the same `Message-ID` with its `From` rewritten, never speaks for it
//! (§AR-networks.4.1, §FS-record.6.1). Where such a copy is all there is of
//! Akoe's own accepted message, as while its Sent filing waits on its next
//! pass, the message is left out, and the answer goes on showing its frozen
//! bytes.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use time::OffsetDateTime;

use akoe_model::mail::{MailIndexRow, MailLocation};
use akoe_model::message::{Addressing, Attachments, ObservedMessage, Recipients};
use akoe_model::{NativeId, PersonId, Timestamp};
use akoe_net::observation::{
    Observation, ObservedConversation, ReadFailure, RoomFact, Venue, VenueFact,
};

use super::{Plan, Read, store_failed, unfinished};
use crate::address::author_form;
use crate::body::{self, Body};
use crate::headers::{native_id, own_rank};

/// How many bodies one fetch asks for.
const BODY_CHUNK: usize = 20;

/// The author of a message with no usable `From`, which names no one (§FS-names.4.4.1).
const NO_FROM: &str = "(no-from)";

/// The rank of a copy neither in Sent nor `From` the owner ([`own_rank`]).
const OTHERS: u8 = 2;

enum Kind {
    Live,
    Retired,
    Held,
}

/// Which of a message's copies speaks for it: its copy in Sent, then one whose
/// `From` is one of the owner's identities, then any other, each in the
/// folders' reading order (§AR-networks.4.1).
struct Ranking {
    order: Vec<String>,
    sent: BTreeSet<String>,
    owner: Vec<String>,
}

impl Ranking {
    fn key(&self, row: &MailIndexRow) -> (u8, usize) {
        let folder = &row.location.folder;
        let own = own_rank(row, self.sent.contains(folder), &self.owner);
        let place = self.order.iter().position(|f| f == folder);
        (own, place.unwrap_or(usize::MAX))
    }
}

impl Read<'_> {
    fn roots(&mut self, ids: &[NativeId]) -> BTreeSet<usize> {
        ids.iter().filter_map(|id| self.threads.root(id)).collect()
    }

    fn ranking(&self) -> Ranking {
        Ranking {
            order: self.folders.iter().map(|f| f.name.clone()).collect(),
            sent: self
                .folders
                .iter()
                .filter(|f| f.sent)
                .map(|f| f.name.clone())
                .collect(),
            owner: self
                .scope
                .owner
                .iter()
                .map(|p| p.as_str().to_lowercase())
                .collect(),
        }
    }

    /// Leaves out Akoe's own messages no read has shown whose every present
    /// copy is neither in Sent nor `From` the owner: a list's copy of one,
    /// read before its Sent filing, never speaks for it, so its author, words
    /// and `mine` stay its frozen bytes' until the owner's copy is read
    /// (§AR-networks.4.1).
    pub(crate) fn withhold(&mut self) -> Result<(), ReadFailure> {
        let ranking = self.ranking();
        let mut best: BTreeMap<NativeId, u8> = BTreeMap::new();
        for row in self.present.values() {
            let rank = ranking.key(row).0;
            let b = best.entry(native_id(row)).or_insert(rank);
            *b = (*b).min(rank);
        }
        best.retain(|_, rank| *rank == OTHERS);
        if best.is_empty() {
            return Ok(());
        }
        let own = self.cache.own_unshown().map_err(store_failed)?;
        self.withheld = best.into_keys().filter(|id| own.contains(id)).collect();
        Ok(())
    }

    /// Every present copy of each message of the live threads, the one that
    /// speaks for it first.
    fn copies(&mut self, live: &BTreeSet<usize>) -> BTreeMap<NativeId, VecDeque<MailLocation>> {
        let ranking = self.ranking();
        let mut rows: Vec<MailIndexRow> = self.present.values().cloned().collect();
        rows.sort_by_key(|r| ranking.key(r));
        let mut copies: BTreeMap<NativeId, VecDeque<MailLocation>> = BTreeMap::new();
        for row in rows {
            let id = native_id(&row);
            if self.withheld.contains(&id) {
                continue;
            }
            if self.threads.root(&id).is_some_and(|r| live.contains(&r)) {
                copies.entry(id).or_default().push_back(row.location);
            }
        }
        copies
    }

    /// Fetches the live threads' bodies (§AR-networks.4 step 6).
    pub(crate) async fn bodies(
        &mut self,
        plan: &Plan,
    ) -> Result<BTreeMap<NativeId, Body>, ReadFailure> {
        let live = self.roots(&plan.live);
        let mut copies = self.copies(&live);
        let mut out = BTreeMap::new();
        // Each round asks for the first copy left of every message still
        // without a body. A copy that returns nothing is gone from its folder,
        // not the message from the account, so the next copy is tried.
        loop {
            let mut by_folder: BTreeMap<String, Vec<(u32, NativeId)>> = BTreeMap::new();
            for (id, locs) in &copies {
                if let Some(loc) = locs.front().filter(|_| !out.contains_key(id)) {
                    by_folder
                        .entry(loc.folder.clone())
                        .or_default()
                        .push((loc.uid, id.clone()));
                }
            }
            if by_folder.is_empty() {
                break;
            }
            for (name, members) in by_folder {
                self.open(&name).await?;
                for chunk in members.chunks(BODY_CHUNK) {
                    let uids: Vec<u32> = chunk.iter().map(|(u, _)| *u).collect();
                    let fetched = self
                        .imap
                        .fetch(&uids, "(UID BODY.PEEK[])")
                        .await
                        .map_err(|_| unfinished(&name))?;
                    for (uid, id) in chunk {
                        match fetched
                            .iter()
                            .find(|x| x.uid == *uid)
                            .and_then(|x| x.body.as_ref())
                        {
                            Some(bytes) => {
                                out.insert(id.clone(), body::parse(bytes));
                            }
                            None => {
                                let gone = copies.get_mut(id).and_then(VecDeque::pop_front);
                                if let Some(loc) = gone {
                                    let row = self.present.remove(&loc);
                                    let id = row.and_then(|r| r.headers.message_id);
                                    self.drop_row(&loc, id.as_ref())?;
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// Whether the record holds any of `ids` (§AR-networks.4 step 4).
    fn held(&mut self, ids: &[NativeId]) -> Result<bool, ReadFailure> {
        for id in ids {
            if self
                .cache
                .conversation_of(id)
                .map_err(store_failed)?
                .is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The observation: every live thread whole with its words, every retired
    /// thread and every thread the record holds with what this read found.
    pub(crate) fn report(
        &mut self,
        plan: &Plan,
        bodies: &BTreeMap<NativeId, Body>,
    ) -> Result<Observation, ReadFailure> {
        let live = self.roots(&plan.live);
        let retired = self.roots(&plan.retired);
        let mut groups: BTreeMap<usize, Vec<NativeId>> = BTreeMap::new();
        for id in self.threads.ids() {
            if let Some(r) = self.threads.root(&id) {
                groups.entry(r).or_default().push(id);
            }
        }
        let ranking = self.ranking();
        let mut rows_by_root: BTreeMap<usize, BTreeMap<NativeId, Vec<MailIndexRow>>> =
            BTreeMap::new();
        let mut present: Vec<MailIndexRow> = self.present.values().cloned().collect();
        // The copy that speaks for each message first, the one its body was read from.
        present.sort_by_key(|r| ranking.key(r));
        for row in present {
            let id = native_id(&row);
            if self.withheld.contains(&id) {
                continue;
            }
            if let Some(r) = self.threads.root(&id) {
                rows_by_root
                    .entry(r)
                    .or_default()
                    .entry(id)
                    .or_default()
                    .push(row);
            }
        }
        let mut conversations = Vec::new();
        for (root, copies) in rows_by_root {
            let aliases = groups.remove(&root).unwrap_or_default();
            let kind = if live.contains(&root) {
                Kind::Live
            } else if retired.contains(&root) {
                Kind::Retired
            } else if self.held(&aliases)? {
                Kind::Held
            } else {
                continue;
            };
            let mut messages = Vec::new();
            for (id, rows) in &copies {
                let body = bodies.get(id);
                if matches!(kind, Kind::Live) && body.is_none() {
                    // Present yet unread: a partial thread is never answered
                    // as complete (§FS-record.1.2).
                    let folder = rows.first().map_or("", |r| r.location.folder.as_str());
                    return Err(unfinished(folder));
                }
                messages.push(message(id, rows, &ranking.sent, body));
            }
            if messages.is_empty() {
                continue;
            }
            messages
                .sort_by(|a, b| (a.received_at, &a.native_id).cmp(&(b.received_at, &b.native_id)));
            // The first message's first present copy, from its own thread's
            // rows: a scan of the mailbox per thread made a read quadratic.
            let name = copies
                .get(&messages[0].native_id)
                .and_then(|rows| rows.first())
                .and_then(|r| r.headers.subject.clone());
            conversations.push(ObservedConversation {
                venue: VenueFact {
                    venue: Venue::MailThread,
                    room: RoomFact::Direct,
                    aliases,
                    name,
                    link: None,
                },
                selected: !matches!(kind, Kind::Held),
                messages,
                reactions: Vec::new(),
                revisions: Vec::new(),
                tombstones: Vec::new(),
            });
        }
        conversations.sort_by(|a, b| {
            let key = |c: &ObservedConversation| {
                (c.messages[0].received_at, c.messages[0].native_id.clone())
            };
            key(a).cmp(&key(b))
        });
        Ok(Observation {
            completed_at: Timestamp::new(OffsetDateTime::now_utc()),
            conversations,
            cursor: None,
        })
    }
}

/// One message from its present copies, the one that speaks for it first;
/// `Bcc` comes from a copy in Sent.
fn message(
    id: &NativeId,
    rows: &[MailIndexRow],
    sent: &BTreeSet<String>,
    body: Option<&Body>,
) -> ObservedMessage {
    let row = rows.first().expect("a message has a copy");
    let bcc = rows
        .iter()
        .find(|r| sent.contains(&r.location.folder))
        .map(|r| r.bcc.clone())
        .unwrap_or_default();
    ObservedMessage {
        native_id: id.clone(),
        author: author(row),
        author_name: body.and_then(|b| b.author_name.clone()),
        sent_at: row.date.unwrap_or(row.internal_date),
        received_at: Some(row.internal_date),
        words: body.map(|b| b.words.clone()),
        attachments: body.map_or(Attachments::Unknown, |b| {
            Attachments::Known(b.attachments.clone())
        }),
        addressing: Addressing::default(),
        task: None,
        thread_mark: None,
        recipients: Some(Recipients {
            to: row.headers.to.clone(),
            cc: row.headers.cc.clone(),
            bcc,
        }),
    }
}

/// A copy's author, its first `From` address, or one that names no one
/// (§FS-names.4.4.1).
pub(crate) fn author(row: &MailIndexRow) -> PersonId {
    row.headers
        .from
        .first()
        .and_then(|f| author_form(f).parse().ok())
        .unwrap_or_else(|| NO_FROM.parse().expect("a valid person id"))
}
