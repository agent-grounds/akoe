//! Which source answers a unit: the declared scope that holds its
//! conversation now, and whether its room's attention mode admits it
//! (§FS-names.6, §FS-record.7.1, §FS-names.3.1).
//!
//! A mail thread is held by the scope its label room, or none, belongs to; a
//! stream by the scope that names its chat or room, unless that scope reads the
//! room `none`; a native thread by its parent room's scope, whole, and in a
//! room read `addressed` only once a message addresses the owner or the owner
//! wrote in it. A thread whose parent room cannot be established is reported
//! only from a scope that reads every room it admits with `all`; a scope that
//! admits rooms otherwise cannot vouch for it (§FS-names.3.1).

use akoe_config::{Account, Source, VenueRef};
use akoe_model::scope::{ChatSelection, NetworkScope};
use akoe_model::{AttentionMode, Room, Scope};
use akoe_store::{ConversationRecord, ConversationVenue, MemberRecord, UnitRecord};
use akoe_units::Reading;

/// Whether a scope answers a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The scope reports it.
    Yes,
    /// Another scope does, or none.
    No,
    /// A thread with no parent room, in a scope that does not read every
    /// room with `all`: the source cannot vouch (§FS-names.3.1).
    Unsupported,
}

/// Whether `scope` answers `unit` of `conv`; `members` are the unit's, for a
/// native thread in a room read `addressed`.
pub fn held(
    account: &Account,
    scope: &Scope,
    conv: &ConversationRecord,
    unit: &UnitRecord,
    members: &[MemberRecord],
) -> Held {
    let is = |s: Option<&Source>| {
        if s.is_some_and(|s| s.scope.name == scope.name) {
            Held::Yes
        } else {
            Held::No
        }
    };
    match &conv.venue {
        ConversationVenue::MailThread => {
            let label = match &conv.room {
                Some(Room::Mail { label, .. }) => Some(label.as_str()),
                _ => None,
            };
            is(account.source_holding(VenueRef::MailThread { label }))
        }
        ConversationVenue::Stream(id) => {
            let venue = match &conv.room {
                Some(r) => VenueRef::Room(r),
                None => VenueRef::Direct(id),
            };
            let Some(holder) = account.source_holding(venue) else {
                return Held::No;
            };
            let split = account.sources.len() > 1;
            if !Reading::of_scope(&holder.scope, split, id, conv.room.as_ref()).answers() {
                return Held::No;
            }
            match &unit.scope {
                Some(s) if s == &scope.name => Held::Yes,
                Some(_) => Held::No,
                None => is(Some(holder)),
            }
        }
        ConversationVenue::Thread(_) if conv.parent_unknown => unparented(scope),
        ConversationVenue::Thread(_) => match &conv.room {
            Some(room) => {
                let holder = account.source_holding(VenueRef::Room(room));
                let mode = holder.map(|h| match &h.scope.network {
                    NetworkScope::Chat(c) => c.mode_of(room),
                    NetworkScope::Mail(_) => AttentionMode::None,
                });
                match mode {
                    Some(AttentionMode::All) => is(holder),
                    Some(AttentionMode::Addressed)
                        if members.iter().any(|m| m.mine || m.addresses_owner) =>
                    {
                        is(holder)
                    }
                    _ => Held::No,
                }
            }
            None => is(account
                .direct_source()
                .or_else(|| (account.sources.len() == 1).then(|| &account.sources[0]))),
        },
    }
}

/// A thread whose parent room is unknown (§FS-names.3.1).
fn unparented(scope: &Scope) -> Held {
    let NetworkScope::Chat(chat) = &scope.network else {
        return Held::No;
    };
    let admits_rooms = match &chat.selection {
        ChatSelection::Direct => false,
        ChatSelection::Rooms | ChatSelection::Both => true,
        ChatSelection::Named { rooms, .. } => !rooms.is_empty(),
    };
    if !admits_rooms {
        Held::No
    } else if chat.reads_every_room_with_all() {
        Held::Yes
    } else {
        Held::Unsupported
    }
}
