//! What a read or a keeper's event observed, written in one transaction before
//! anything answers from it (§AR-overview.4.1, §AR-networks.2).
//!
//! Each conversation is found by its venue, or for a mail thread by any of its
//! `Message-ID`s, and made when new; two that one thread's ids name are merged
//! (§FS-names.1.3, §FS-names.1.4). A selected mail thread is marked so under
//! the read's scope version only where that scope holds it (§FS-record.7.2).
//! Its messages are recorded with the generation the ledger's rule gives each
//! ([`observe::message`], §AR-ledger.5), a stream's cut into units as they are
//! recorded, then its revisions, tombstones, reactions and tasks. A mail message's words are never
//! written (§FS-record.1.1): what the answer shows of them is handed back as
//! [`Found`], for this answer only.

use std::collections::BTreeSet;

use akoe_model::message::{Attachments, ObservedMessage, Reaction, Revision, Tombstone};
use akoe_model::{ConversationKey, NativeId, Network, PersonId, Scope, Timestamp};
use akoe_net::facts::WordsKept;
use akoe_net::observation::{ObservedConversation, RoomFact, Venue, VenueFact};
use akoe_rpc::RpcError;
use akoe_store::{AliasOutcome, ConversationVenue, NewConversation, NewMessage, Tx, UnitId};
use akoe_units::Moment;

use super::holding::{Held, held};
use super::stream::Cutter;
use super::{failed, own, title};
use crate::ledger_store::{LedgerDbTx, observe};

/// What the transaction knows of the account beside the observation.
pub struct Recording<'a> {
    /// The account's file.
    pub account: &'a akoe_config::Account,
    /// The owner's identities on its network (§FS-names.4.2).
    pub owner: &'a [PersonId],
    /// Where its network keeps a message's words (§AR-store.4).
    pub words: WordsKept,
    /// The scope a read was made under, which marks a mail thread selected
    /// (§FS-record.7.2); none for a keeper's event.
    pub scope: Option<&'a Scope>,
    /// Now, and how far the account vouches for a unit's quiet.
    pub moment: Moment,
}

impl Recording<'_> {
    /// Whether one of the owner's identities wrote as `author`; a mail address
    /// is compared without its case (§FS-names.4.2).
    pub fn mine(&self, author: &PersonId) -> bool {
        self.owner.iter().any(|o| {
            o == author
                || (self.account.network == Network::Mail
                    && o.as_str().eq_ignore_ascii_case(author.as_str()))
        })
    }
}

/// A conversation as this read found it, beyond the record: the mail
/// subject and the messages with their words, which the answer shows and the
/// store never holds.
#[derive(Debug, Clone)]
pub struct Found {
    /// The conversation, the canonical one of its merge set.
    pub key: ConversationKey,
    /// The network's name for it: a mail thread's first subject.
    pub name: Option<String>,
    /// The link the network issues for it.
    pub link: Option<String>,
    /// Whether the scope selects it.
    pub selected: bool,
    /// Its messages as read.
    pub messages: Vec<ObservedMessage>,
}

/// One [`Found`] per merge set: a read that found two conversations of one
/// thread shows the members of both, and the subject of the earliest first
/// message (§FS-names.1.4, §FS-interfaces.3.4).
pub fn by_thread(found: Vec<Found>) -> Vec<Found> {
    let first = |f: &Found| {
        f.messages
            .first()
            .map(|m| (m.received_at.unwrap_or(m.sent_at), m.native_id.clone()))
    };
    let mut out: Vec<Found> = Vec::with_capacity(found.len());
    for f in found {
        let Some(held) = out.iter_mut().find(|o| o.key == f.key) else {
            out.push(f);
            continue;
        };
        if !f.messages.is_empty() && (held.messages.is_empty() || first(&f) < first(held)) {
            held.name = f.name.clone();
        }
        held.selected |= f.selected;
        held.link = held.link.take().or(f.link);
        for m in f.messages {
            if !held.messages.iter().any(|h| h.native_id == m.native_id) {
                held.messages.push(m);
            }
        }
    }
    out
}

/// Records one observed conversation and returns what the answer needs of it.
pub fn conversation(
    tx: &mut LedgerDbTx<'_>,
    how: &Recording<'_>,
    c: &ObservedConversation,
    at: Timestamp,
) -> Result<Found, RpcError> {
    let key = locate(tx.store(), &c.venue, &c.messages, at)?;
    if let (Venue::MailThread, Some(scope), true) = (&c.venue.venue, how.scope, c.selected) {
        // §FS-record.7.2: only the scope holding the thread marks it, so no other scope's read
        // moves it out from under the version its holder selected it by.
        let conv = tx.store().conversation_known(key).map_err(failed)?;
        if held(how.account, scope, &conv, &[]) == Held::Yes {
            tx.store()
                .mark_selected(key, scope.version, at)
                .map_err(failed)?;
        }
    }
    let mut cutter = Cutter::load(
        tx.store(),
        how.account,
        how.owner,
        key,
        c.venue.name.clone(),
        how.moment,
    )
    .map_err(failed)?;
    let unit = thread_unit(tx.store(), key)?;
    for m in &c.messages {
        message(tx, how, key, unit, cutter.as_mut(), m)?;
    }
    edits(tx.store(), how, key, &c.revisions, &c.tombstones)?;
    for r in &c.reactions {
        reaction(tx.store(), how, key, cutter.as_mut(), r)?;
    }
    if let Some(cutter) = cutter.as_mut() {
        cutter.check(tx.store()).map_err(failed)?;
    }
    Ok(Found {
        key: tx.store().canonical(key).map_err(failed)?,
        name: c.venue.name.clone(),
        link: c.venue.link.clone(),
        selected: c.selected,
        messages: c.messages.clone(),
    })
}

/// A thread's one unit, which each of its messages joins; none for a stream,
/// whose messages the cutter places (§AR-store.2.1).
pub fn thread_unit(store: &Tx<'_>, key: ConversationKey) -> Result<Option<UnitId>, RpcError> {
    let conv = store.conversation_known(key).map_err(failed)?;
    if matches!(conv.venue, ConversationVenue::Stream(_)) {
        return Ok(None);
    }
    store.newest_unit(conv.canonical).map_err(failed)
}

/// Records one message of `key`'s conversation, in `thread_unit` for a
/// thread, and places it in its stream.
pub fn message(
    tx: &mut LedgerDbTx<'_>,
    how: &Recording<'_>,
    key: ConversationKey,
    thread_unit: Option<UnitId>,
    cutter: Option<&mut Cutter>,
    m: &ObservedMessage,
) -> Result<(), RpcError> {
    let own = own::recorded(tx.store(), how, key, m)?;
    let m = own.as_ref().unwrap_or(m);
    let mine = own.is_some() || how.mine(&m.author);
    let recorded = observe::message(
        tx,
        key,
        thread_unit,
        &NewMessage {
            message: m,
            mine,
            addresses_owner: m.addressing.addresses(how.owner),
            keep_words: how.words == WordsKept::Record,
        },
    )
    .map_err(|e| RpcError::internal(format!("the ledger: {e}")))?;
    let store = tx.store();
    if recorded.new && how.words == WordsKept::Cache {
        store
            .put_chat_cache(recorded.id, m.words.as_deref(), &m.attachments)
            .map_err(failed)?;
    }
    if let Some(c) = cutter {
        if recorded.new {
            c.place(store, m, mine).map_err(failed)?;
        } else if let Some(state) = m.task {
            c.task(m, state);
        }
    }
    if !recorded.new
        && let Some(state) = m.task
    {
        store.set_task(key, &m.native_id, state).map_err(failed)?;
    }
    Ok(())
}

/// Records a reaction added or removed; it advances no generation
/// (§AR-ledger.5).
pub fn reaction(
    store: &Tx<'_>,
    how: &Recording<'_>,
    key: ConversationKey,
    cutter: Option<&mut Cutter>,
    r: &Reaction,
) -> Result<(), RpcError> {
    let mine = how.mine(&r.author);
    if store.record_reaction(key, r, mine).map_err(failed)?
        && let Some(c) = cutter
    {
        c.react(r);
    }
    Ok(())
}

/// Records edits and deletions; each advances its conversation's generation
/// in the store's one rule (§AR-ledger.5), and rewrites the title of a unit
/// that came from the message (§FS-interfaces.3.4).
pub fn edits(
    store: &Tx<'_>,
    how: &Recording<'_>,
    key: ConversationKey,
    revisions: &[Revision],
    tombstones: &[Tombstone],
) -> Result<(), RpcError> {
    let keep = how.words == WordsKept::Record;
    for rev in revisions {
        let old = words_of(store, key, &rev.message)?;
        if let Some(e) = store.record_revision(key, rev, keep).map_err(failed)? {
            let new = title::line(rev.words.as_deref(), &Attachments::Unknown);
            retitle(store, e.message, &old, &new)?;
        }
    }
    for t in tombstones {
        let old = words_of(store, key, &t.message)?;
        if let Some(e) = store.record_tombstone(key, t).map_err(failed)? {
            retitle(
                store,
                e.message,
                &old,
                &title::deleted(t.deletion_text.as_deref()),
            )?;
        }
    }
    Ok(())
}

/// The words a title holds of `native` now.
fn words_of(store: &Tx<'_>, key: ConversationKey, native: &NativeId) -> Result<String, RpcError> {
    let members = store.messages_of(key).map_err(failed)?;
    Ok(members
        .iter()
        .find(|m| &m.native_id == native)
        .map(|m| match &m.tombstone {
            Some(t) => title::deleted(t.deletion_text.as_deref()),
            None => title::line(m.words.as_deref(), &m.attachments),
        })
        .unwrap_or_default())
}

fn retitle(
    store: &Tx<'_>,
    message: akoe_store::ObservedId,
    old: &str,
    new: &str,
) -> Result<(), RpcError> {
    for unit in store.units_titled_from(message).map_err(failed)? {
        if let Some(current) = store.unit_known(unit).map_err(failed)?.title {
            let rewritten = title::rewrite(&current, old, new);
            store.set_title(unit, Some(&rewritten)).map_err(failed)?;
        }
    }
    Ok(())
}

/// The conversation of `venue`, made when new; a mail thread's ids that name
/// two conversations merge them (§FS-names.1.3, §FS-names.1.4).
pub fn locate(
    store: &Tx<'_>,
    venue: &VenueFact,
    messages: &[ObservedMessage],
    at: Timestamp,
) -> Result<ConversationKey, RpcError> {
    let (room, parent_unknown) = match &venue.room {
        RoomFact::Direct => (None, false),
        RoomFact::In(room) => (Some(room.clone()), false),
        RoomFact::ParentUnknown => (None, true),
    };
    let make = |v: ConversationVenue| -> Result<ConversationKey, RpcError> {
        let created = store
            .create_conversation(&NewConversation {
                venue: v,
                room: room.clone(),
                parent_unknown,
                first_seen: at,
            })
            .map_err(failed)?;
        Ok(created.key)
    };
    let native = match &venue.venue {
        Venue::MailThread => None,
        Venue::Thread { id } => Some(ConversationVenue::Thread(id.clone())),
        Venue::Stream { id } => Some(ConversationVenue::Stream(id.clone())),
    };
    if let Some(v) = native {
        return match store.find_venue(&v).map_err(failed)? {
            Some(key) => Ok(key),
            None => make(v),
        };
    }
    let forms: BTreeSet<&NativeId> = venue
        .aliases
        .iter()
        .chain(messages.iter().map(|m| &m.native_id))
        .collect();
    let mut held = BTreeSet::new();
    for form in &forms {
        if let Some(k) = store.conversation_of(form).map_err(failed)? {
            held.insert(store.canonical(k).map_err(failed)?);
        }
    }
    let key = match held.first() {
        Some(k) => *k,
        None => make(ConversationVenue::MailThread)?,
    };
    for other in held.iter().skip(1) {
        store.merge(key, *other, at).map_err(failed)?;
    }
    for form in forms {
        if let AliasOutcome::Other(other) = store.add_alias(form, key, at).map_err(failed)? {
            store.merge(key, other, at).map_err(failed)?;
        }
    }
    store.canonical(key).map_err(failed)
}
