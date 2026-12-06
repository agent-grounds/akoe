//! A unit as the read methods answer it, built from the store and, for mail,
//! from the bodies just read (§AR-overview.4.1, §AR-rpc.2.1, §AR-forge.2).
//!
//! A mail unit shows only the members this read found on the server, with the
//! words just read, and Akoe's own accepted message no read has shown yet, as
//! its Sent copy will read; Akoe's own mail, shown or not, is placed by the
//! `Date` it was rendered with (§AR-networks.4, §AR-forge.2.1,
//! §FS-interfaces.3.4); a chat unit shows every member the store holds. A unit
//! carries a reply descriptor only where it is live, a thread or its stream's
//! newest unit, and only where the method puts one at all (§AR-forge.4). Its reasons are §FS-names.3.2's facts, none
//! for a conversation with no room.

use std::collections::BTreeMap;

use akoe_model::message::{Attachments, ObservedMessage};
use akoe_model::payload::Payload;
use akoe_model::{
    AccountUuid, NativeId, PersonId, Reason, ReplyDescriptor, Room, Timestamp, UnitKind,
};
use akoe_net::NetworkFacts;
use akoe_rpc::RpcError;
use akoe_rpc::views::{MessageView, ReactionView, ThreadUnit, UnitView};
use akoe_store::{ConversationRecord, ConversationVenue, MemberRecord, Tx, UnitRecord};

use super::record::Found;
use super::{failed, title};

/// How a method answers a unit.
pub struct Answering<'a> {
    /// The account's network facts.
    pub facts: &'a NetworkFacts,
    /// The account's UUID, which a descriptor names.
    pub uuid: AccountUuid,
    /// The owner's identities, for a mail label room's `mentioned`.
    pub owner: &'a [PersonId],
    /// The account's own address, which its accepted mail is from.
    pub from: Option<PersonId>,
    /// Whether a live unit carries a descriptor: where the account can send,
    /// and for `messages` and `wait` where `replies` is on (§AR-rpc.2.1).
    pub descriptors: bool,
    /// Whether a message names its operation and `as` project, as `thread`
    /// does; `messages` names neither (§FS-names.3.4).
    pub provenance: bool,
}

/// One unit's members as shown, with when the unit last moved and, for mail
/// just read, the subject of its first member, which titles it.
struct Shown {
    members: Vec<Member>,
    updated_at: Option<Timestamp>,
    subject: Option<String>,
}

/// One member as shown: its view, what reasons read of it, its place, a tie
/// in its time broken by its native id (§AR-forge.2.1), and its subject's source.
struct Member {
    view: MessageView,
    addresses_owner: bool,
    order: Option<Timestamp>,
    native: String,
    subject: Subject,
}

/// Where a mail member's subject is read from.
enum Subject {
    /// A message the read found: the mail index, which the read refilled.
    Indexed(NativeId),
    /// Akoe's own mail no read has shown: its frozen bytes.
    Own(Option<String>),
}

/// The unit's members: for mail, those this read found plus Akoe's own
/// accepted message no read has shown; otherwise every one the store holds.
fn shown(
    tx: &Tx<'_>,
    a: &Answering<'_>,
    unit: &UnitRecord,
    conv: &ConversationRecord,
    found: Option<&Found>,
) -> Result<Shown, RpcError> {
    let read: Option<BTreeMap<&NativeId, &ObservedMessage>> =
        found.map(|f| f.messages.iter().map(|m| (&m.native_id, m)).collect());
    let mut kept = Vec::new();
    for m in tx.members(unit.id).map_err(failed)? {
        let body = match &read {
            Some(read) => match read.get(&m.native_id) {
                Some(body) => Some(*body),
                None => continue,
            },
            None => None,
        };
        kept.push((m, body));
    }
    if read.is_some() {
        // The store places a filed Sent copy by its INTERNALDATE; a mail thread goes by
        // each member's place, ties by native id (§AR-forge.2.1, §FS-interfaces.3.4).
        kept.sort_by(|(m, _), (n, _)| m.mail_place().cmp(&n.mail_place()));
    }
    let mut members = Vec::new();
    for (m, body) in kept {
        let addresses = m.addresses_owner || body.is_some_and(|b| names_owner(b, a.owner));
        // Akoe's own mail keeps the place it had before its Sent copy was read (§AR-forge.2.1).
        let order = match (&read, m.operation) {
            (Some(_), Some(_)) => Some(m.sent_at),
            _ => m.received_at,
        };
        members.push(Member {
            view: view(a, &m, body),
            addresses_owner: addresses,
            order,
            native: m.native_id.as_str().to_owned(),
            subject: Subject::Indexed(m.native_id.clone()),
        });
    }
    if read.is_some() {
        own_unshown(tx, a, conv, &mut members)?;
    }
    let updated_at = match &read {
        Some(_) => members.iter().filter_map(|m| m.order).max(),
        None => unit.updated_at,
    };
    // The first member by its place titles a mail thread, Akoe's own by its Date
    // whether or not its Sent copy is filed (§FS-interfaces.3.4.1, §AR-forge.2.1).
    let first = members.first().filter(|_| read.is_some());
    let subject = match first.map(|m| &m.subject) {
        Some(Subject::Own(s)) => s.clone(),
        Some(Subject::Indexed(id)) => match tx.mail_rows_of(id).map_err(failed)?.first() {
            Some(row) => row.headers.subject.clone(),
            None => found.and_then(|f| f.name.clone()),
        },
        None => None,
    };
    Ok(Shown {
        members,
        updated_at,
        subject,
    })
}

/// Whether a mail names one of the owner's identities in To or Cc, which is a
/// mail label room's `mentioned` (§FS-names.3.2).
fn names_owner(m: &ObservedMessage, owner: &[PersonId]) -> bool {
    m.recipients.as_ref().is_some_and(|r| {
        r.to.iter()
            .chain(&r.cc)
            .any(|x| owner.iter().any(|o| o.as_str().eq_ignore_ascii_case(x)))
    })
}

/// Akoe's own accepted mail no read has shown yet, as a read of its Sent copy
/// will show it: its `Date` as `when` and its place, a tie broken by its
/// `Message-ID` as by the copy's native id, and its words decoded as
/// a read decodes them, from its frozen bytes; where they are no mail with a
/// `Date`, its acceptance time and the words it was asked to send
/// (§AR-forge.2.1, §FS-interfaces.3.4, §FS-interfaces.3.4.1).
fn own_unshown(
    tx: &Tx<'_>,
    a: &Answering<'_>,
    conv: &ConversationRecord,
    members: &mut Vec<Member>,
) -> Result<(), RpcError> {
    let Some(from) = &a.from else {
        return Ok(());
    };
    for op in tx.accepted_unshown(conv.key).map_err(failed)? {
        let (Some(at), Some(payload)) = (op.outcome_at, &op.payload) else {
            continue;
        };
        let back = op.frozen.as_deref().and_then(akoe_net_mail::read_back);
        let (at, text, subject) = match back {
            Some(back) => (back.when, back.words, back.subject),
            None => match payload {
                Payload::Reply { text } => (at, text.clone(), None),
                Payload::Send(s) => (at, s.body.clone(), s.subject.clone()),
            },
        };
        let view = MessageView {
            author: from.clone(),
            author_name: None,
            mine: true,
            when: at,
            text,
            attachments: a.facts.observes_attachments.then(Vec::new),
            reactions: None,
            task: None,
            revision: 1,
            edited: false,
            deleted: false,
            operation: a.provenance.then_some(op.number),
            as_project: if a.provenance {
                op.project.clone()
            } else {
                None
            },
        };
        // A tie goes by the Message-ID its Sent copy will be read under (§AR-forge.2.1).
        let native = op
            .native_id
            .as_ref()
            .map(|n| n.as_str().to_owned())
            .unwrap_or_default();
        let place = members
            .iter()
            .position(|m| m.order.is_some_and(|o| (o, &m.native) > (at, &native)))
            .unwrap_or(members.len());
        members.insert(
            place,
            Member {
                view,
                addresses_owner: false,
                order: Some(at),
                native,
                subject: Subject::Own(subject),
            },
        );
    }
    Ok(())
}

/// One message's view: the newest words, a deletion's text in place of them,
/// files and reactions only where the network observes them (§AR-forge.2).
fn view(a: &Answering<'_>, m: &MemberRecord, body: Option<&ObservedMessage>) -> MessageView {
    let deleted = m.tombstone.is_some();
    let text = match (&m.tombstone, body) {
        (Some(t), _) => title::deleted(t.deletion_text.as_deref()),
        (None, Some(b)) => b.words.clone().unwrap_or_default(),
        (None, None) => m.words.clone().unwrap_or_default(),
    };
    let files = body.map_or(&m.attachments, |b| &b.attachments);
    let attachments = match (a.facts.observes_attachments, deleted, files) {
        (false, _, _) => None,
        (true, true, _) => Some(Vec::new()),
        (true, false, Attachments::Known(v)) => Some(v.clone()),
        (true, false, Attachments::Unknown) => None,
    };
    let reactions = a.facts.reports_reactions.then(|| {
        let mut by: BTreeMap<&str, ReactionView> = BTreeMap::new();
        for r in &m.reactions {
            let e = by.entry(&r.emoji).or_insert_with(|| ReactionView {
                emoji: r.emoji.clone(),
                users: Vec::new(),
                mine: false,
            });
            e.users.push(r.person.clone());
            e.mine |= r.mine;
        }
        by.into_values().collect()
    });
    MessageView {
        author: m.author.clone(),
        author_name: m.author_name.clone(),
        mine: m.mine,
        when: m.sent_at,
        text,
        attachments,
        reactions,
        task: m.task,
        revision: m.revision,
        edited: m.revision >= 2,
        deleted,
        operation: a.provenance.then_some(m.operation).flatten(),
        as_project: if a.provenance {
            m.project.clone()
        } else {
            None
        },
    }
}

/// §FS-names.3.2's reasons: none without a room.
fn reasons(room: Option<&Room>, members: &[Member]) -> Vec<Reason> {
    if room.is_none() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if members.iter().any(|m| m.addresses_owner) {
        out.push(Reason::Mentioned);
    }
    if members.iter().any(|m| m.view.mine) {
        out.push(Reason::InThread);
    }
    if members.first().is_some_and(|m| m.view.mine) {
        out.push(Reason::Authored);
    }
    out
}

/// The unit's title: stored for a chat unit, for mail its first member's subject,
/// else its first message's first line (§FS-interfaces.3.4).
fn title_of(
    unit: &UnitRecord,
    conv: &ConversationRecord,
    found: Option<&Found>,
    s: &Shown,
) -> String {
    if let Some(t) = &unit.title {
        return t.clone();
    }
    if conv.venue == ConversationVenue::MailThread {
        return title::mail(s.subject.as_deref());
    }
    if let Some(name) = found.and_then(|f| f.name.as_deref()) {
        return name.to_owned();
    }
    let first = s.members.first().map(|m| &m.view);
    match first {
        Some(v) if v.deleted => v.text.clone(),
        Some(v) => {
            let files = Attachments::Known(v.attachments.clone().unwrap_or_default());
            title::line(Some(&v.text), &files)
        }
        None => String::new(),
    }
}

fn descriptor(
    a: &Answering<'_>,
    unit: &UnitRecord,
    conv: &ConversationRecord,
) -> Option<ReplyDescriptor> {
    let live = unit.kind == UnitKind::Thread || unit.newest;
    (a.descriptors && live).then(|| ReplyDescriptor::new(a.uuid, conv.canonical, unit.generation))
}

/// The unit as `messages` and `wait` answer it; none for a mail unit of which
/// this read found nothing (§AR-networks.4).
pub fn unit_view(
    tx: &Tx<'_>,
    a: &Answering<'_>,
    unit: &UnitRecord,
    conv: &ConversationRecord,
    found: Option<&Found>,
) -> Result<Option<UnitView>, RpcError> {
    let s = shown(tx, a, unit, conv, found)?;
    let Some(updated_at) = s
        .updated_at
        .or_else(|| s.members.last().map(|m| m.view.when))
    else {
        return Ok(None);
    };
    if s.members.is_empty() {
        return Ok(None);
    }
    Ok(Some(UnitView {
        id: unit.reported.clone(),
        kind: unit.kind,
        title: title_of(unit, conv, found, &s),
        url: found.and_then(|f| f.link.clone()),
        updated_at,
        room: conv.room.clone(),
        reasons: reasons(conv.room.as_ref(), &s.members),
        reply: descriptor(a, unit, conv),
        messages: s.members.into_iter().map(|m| m.view).collect(),
    }))
}

/// The unit as `thread` answers it: retired and sealed units too, each message
/// with its operation (§AR-rpc.2.1, §FS-interfaces.4.2).
pub fn thread_unit(
    tx: &Tx<'_>,
    a: &Answering<'_>,
    unit: &UnitRecord,
    conv: &ConversationRecord,
    found: Option<&Found>,
) -> Result<ThreadUnit, RpcError> {
    let s = shown(tx, a, unit, conv, found)?;
    Ok(ThreadUnit {
        id: unit.reported.clone(),
        kind: unit.kind,
        title: title_of(unit, conv, found, &s),
        room: conv.room.clone(),
        seal: unit.seal,
        retired: unit.retired,
        reply: descriptor(a, unit, conv),
        messages: s.members.into_iter().map(|m| m.view).collect(),
    })
}
