//! An account's sources: each declared scope under the provider name ephor
//! keys its rows by (§FS-interfaces.1.2), the checks that keep a split
//! account's scopes apart (§FS-interfaces.2.2, §FS-names.6), and which source
//! holds a conversation.
//!
//! A `[[scope]]` table names its permanent `provider`, its `name` (`all` unless
//! it says otherwise), the project that owns it on an organization's account,
//! its start date, and its network's choices (§FS-record.7). A conversation is
//! held by at most one scope: a scope that names a direct chat or room holds it
//! ahead of the scope that holds the rest, so moving a chat between them
//! changes its key and nothing else (§FS-names.6).

use akoe_model::scope::{
    ChatScope, ChatSelection, LabelSelection, MailScope, MailSelection, NetworkScope, RoomMode,
    ScopeVersion,
};
use akoe_model::{Network, ProjectName, ProviderName, Room, Scope, ScopeName, StreamId};

use crate::account::Ownership;
use crate::tree::{Doc, Item, Table};
use crate::{chat, mail};

/// One source: a scope of an account, under its provider name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// ephor's permanent key for the source's rows; the printer prints it
    /// unchanged, and `akoe retire` reads a row key by it (§FS-interfaces.1.2).
    pub provider: ProviderName,
    /// The project that owns the scope on an organization's account, whose
    /// registry row claims it as a fallback home (§FS-interfaces.2.2).
    pub project: Option<ProjectName>,
    /// The declared scope, as the adapter reads by it.
    pub scope: Scope,
}

/// A conversation, as far as which scope holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VenueRef<'a> {
    /// A direct chat, by its stream id.
    Direct(&'a StreamId),
    /// A room.
    Room(&'a Room),
    /// A mail thread, with the label of the label room it is in, if any
    /// (§FS-names.3.3).
    MailThread {
        /// The label.
        label: Option<&'a str>,
    },
}

/// Reads one `[[scope]]` table.
pub(crate) fn parse(
    doc: &mut Doc<'_>,
    item: &Item<'_, '_>,
    network: Network,
    ownership: Ownership,
    attention: &[RoomMode],
) -> Option<Source> {
    let mut t = item.table(doc)?;
    let provider = t
        .require(doc, "provider")
        .and_then(|i| i.parse::<ProviderName>(doc));
    let name = t
        .take("name")
        .map_or(Some(ScopeName::all()), |i| i.parse::<ScopeName>(doc));
    let project = t.take("project").map(|i| {
        let p = i.parse::<ProjectName>(doc)?;
        if ownership == Ownership::Own {
            i.fail(
                doc,
                "a scope of the owner's own account belongs to me, never a project",
            );
            return None;
        }
        Some(p)
    });
    let start_date = t.take("start_date").map(|i| (i.date(doc), i));
    let choices = match network {
        Network::Mail => mail::scope(doc, &mut t).map(NetworkScope::Mail),
        _ => chat::scope(doc, &mut t, network, attention).map(NetworkScope::Chat),
    };
    let path = t.path.clone();
    t.finish(doc);
    let start_date = match start_date {
        None => None,
        Some((d, _)) => Some(d?),
    };
    let network = choices?;
    if let NetworkScope::Mail(m) = &network
        && m.selection == MailSelection::Filtered
        && start_date.is_none()
    {
        doc.fail(
            None,
            &path.key("start_date"),
            "the filtered scope reads from a start date",
        );
        return None;
    }
    let project = match project {
        None => None,
        Some(p) => Some(p?),
    };
    let mut scope = Scope {
        name: name?,
        version: ScopeVersion(0),
        start_date,
        owner: Vec::new(),
        network,
    };
    scope.version = crate::version::version(&scope);
    Some(Source {
        provider: provider?,
        project,
        scope,
    })
}

/// Checks that an account's scopes hold no conversation twice, and that the
/// scope holding the direct conversations no other scope names belongs to no
/// project (§FS-interfaces.2.2, §FS-names.6).
pub(crate) fn check(doc: &mut Doc<'_>, path: &crate::error::KeyPath, sources: &[Source]) {
    let at = |i: usize| path.key("scope").index(i);
    for (i, s) in sources.iter().enumerate() {
        let earlier = &sources[..i];
        if earlier.iter().any(|e| e.scope.name == s.scope.name) {
            doc.fail(
                None,
                &at(i).key("name"),
                "two scopes of one account share a name",
            );
        }
        if earlier.iter().any(|e| e.provider == s.provider) {
            doc.fail(
                None,
                &at(i).key("provider"),
                "two scopes share a provider name",
            );
        }
        if catch_all_direct(&s.scope) && s.project.is_some() {
            doc.fail(
                None,
                &at(i).key("project"),
                "the scope that holds the direct conversations no other scope names falls under \
                 me, never a project",
            );
        }
        if let Some(why) = earlier.iter().find_map(|e| overlap(&e.scope, &s.scope)) {
            doc.fail(None, &at(i), why);
        }
    }
}

/// Why two scopes of one account would hold the same conversation, if they do.
fn overlap(a: &Scope, b: &Scope) -> Option<&'static str> {
    match (&a.network, &b.network) {
        (NetworkScope::Mail(a), NetworkScope::Mail(b)) => mail_overlap(a, b),
        (NetworkScope::Chat(a), NetworkScope::Chat(b)) => chat_overlap(a, b),
        _ => None,
    }
}

fn mail_overlap(a: &MailScope, b: &MailScope) -> Option<&'static str> {
    match (&a.labels, &b.labels) {
        (LabelSelection::Any, _) | (_, LabelSelection::Any) => Some(
            "a mail account split by label gives every scope its labels, or \"none\" for the \
             threads in no label room",
        ),
        (LabelSelection::NoRoom, LabelSelection::NoRoom) => {
            Some("only one scope holds the threads in no label room")
        }
        (LabelSelection::Rooms(x), LabelSelection::Rooms(y)) if x.iter().any(|l| y.contains(l)) => {
            Some("a label room is held by one scope only")
        }
        _ => None,
    }
}

fn chat_overlap(a: &ChatScope, b: &ChatScope) -> Option<&'static str> {
    use ChatSelection::{Both, Direct, Named, Rooms};
    match (&a.selection, &b.selection) {
        (Direct | Both, Direct | Both) => {
            Some("only one scope holds the direct chats no other scope names")
        }
        (Rooms | Both, Rooms | Both) => Some("only one scope holds the rooms no other scope names"),
        (
            Named {
                direct: d1,
                rooms: r1,
            },
            Named {
                direct: d2,
                rooms: r2,
            },
        ) if d1.iter().any(|d| d2.contains(d)) || r1.iter().any(|r| r2.contains(r)) => {
            Some("a direct chat or room is named by one scope only")
        }
        _ => None,
    }
}

/// Whether the scope holds the direct conversations no other scope names: a
/// chat scope of direct chats or of both, or a mail scope that holds the
/// threads in no label room, which are direct (§FS-names.3.2).
pub(crate) fn catch_all_direct(scope: &Scope) -> bool {
    match &scope.network {
        NetworkScope::Mail(m) => matches!(m.labels, LabelSelection::Any | LabelSelection::NoRoom),
        NetworkScope::Chat(c) => matches!(c.selection, ChatSelection::Direct | ChatSelection::Both),
    }
}

/// Whether the scope holds any direct conversation, its own catch-all or one
/// it names (§FS-interfaces.2.2).
pub(crate) fn holds_direct(scope: &Scope) -> bool {
    catch_all_direct(scope)
        || matches!(&scope.network, NetworkScope::Chat(c)
            if matches!(&c.selection, ChatSelection::Named { direct, .. } if !direct.is_empty()))
}

/// The source of `sources` that holds `venue`, if any (§FS-names.6).
pub(crate) fn holding<'s>(sources: &'s [Source], venue: VenueRef<'_>) -> Option<&'s Source> {
    fn chat(s: &Source) -> Option<&ChatScope> {
        match &s.scope.network {
            NetworkScope::Chat(c) => Some(c),
            NetworkScope::Mail(_) => None,
        }
    }
    let named = |pick: &dyn Fn(&ChatSelection) -> bool| {
        sources
            .iter()
            .find(|s| chat(s).is_some_and(|c| pick(&c.selection)))
    };
    match venue {
        VenueRef::MailThread { label } => sources.iter().find(|s| match &s.scope.network {
            NetworkScope::Mail(m) => match (&m.labels, label) {
                (LabelSelection::Any, _) | (LabelSelection::NoRoom, None) => true,
                (LabelSelection::Rooms(ls), Some(l)) => ls.iter().any(|x| x == l),
                _ => false,
            },
            NetworkScope::Chat(_) => false,
        }),
        VenueRef::Direct(d) => {
            named(&|sel| matches!(sel, ChatSelection::Named { direct, .. } if direct.contains(d)))
                .or_else(|| {
                    sources.iter().find(|s| {
                        chat(s).is_some_and(|c| {
                            matches!(c.selection, ChatSelection::Direct | ChatSelection::Both)
                                && !c.excluded.contains(d)
                        })
                    })
                })
        }
        VenueRef::Room(r) => {
            named(&|sel| matches!(sel, ChatSelection::Named { rooms, .. } if rooms.contains(r)))
                .or_else(|| named(&|sel| matches!(sel, ChatSelection::Rooms | ChatSelection::Both)))
        }
    }
}

/// Reads every `[[scope]]` of an account.
pub(crate) fn parse_all(
    doc: &mut Doc<'_>,
    t: &mut Table<'_, '_>,
    network: Network,
    ownership: Ownership,
    attention: &[RoomMode],
) -> Option<Vec<Source>> {
    let Some(item) = t.take("scope") else {
        return Some(Vec::new());
    };
    let items = item.array(doc)?;
    let before = doc.problems.len();
    let sources: Vec<Source> = items
        .iter()
        .filter_map(|i| parse(doc, i, network, ownership, attention))
        .collect();
    if doc.problems.len() > before {
        return None;
    }
    check(doc, &t.path, &sources);
    (doc.problems.len() == before).then_some(sources)
}
