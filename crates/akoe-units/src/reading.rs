//! How a stream is read now, and the time passed in with how far the account
//! vouches (§AR-crates.1, §AR-overview.4.1).
//!
//! The cutter keeps no clock and reads no configuration: the account's actor
//! hands it a [`Reading`], built from the declared scope and the room's
//! attention mode (§FS-record.7, §FS-record.7.1), and a [`Moment`], the time
//! and the frontier up to which Akoe vouches for quiet (§FS-names.1.5).

use std::time::Duration;

use akoe_model::UnitKind;
use akoe_model::scope::{ChatSelection, NetworkScope};
use akoe_model::{AttentionMode, CalendarDate, Room, Scope, ScopeName, StreamId, Timestamp};

/// The quiet period of an account that sets no other: 12 hours
/// (§FS-names.1.5).
pub const DEFAULT_QUIET: Duration = Duration::from_secs(12 * 60 * 60);

/// How a stream is read now, from the current configuration (§FS-record.7,
/// §FS-record.7.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// The room's attention mode; `None` for a direct conversation, which has
    /// no mode (§FS-record.7.1, §AR-store.2.1).
    pub mode: Option<AttentionMode>,
    /// Whether a declared scope holds the stream now; one that leaves it out
    /// takes its units out of the answer (§FS-names.6).
    pub held: bool,
    /// The scope that holds it, for an account split into sources by scope;
    /// `None` for an account that is not split (§AR-store.2.1).
    pub scope: Option<ScopeName>,
    /// The scope's start date: a message dated before it is given no unit
    /// (§FS-record.7).
    pub start_date: Option<CalendarDate>,
    /// The quiet period after the owner's last word, [`DEFAULT_QUIET`] unless
    /// the account sets another (§FS-names.1.5).
    pub quiet: Duration,
}

impl Reading {
    /// A direct conversation, cut into episodes (§FS-names.1.5).
    pub fn direct() -> Self {
        Self::with_mode(None)
    }

    /// A room read in `mode` (§FS-record.7.1).
    pub fn room(mode: AttentionMode) -> Self {
        Self::with_mode(Some(mode))
    }

    fn with_mode(mode: Option<AttentionMode>) -> Self {
        Self {
            mode,
            held: true,
            scope: None,
            start_date: None,
            quiet: DEFAULT_QUIET,
        }
    }

    /// How `scope` reads `stream`, a room's stream when `room` is given and a
    /// direct conversation otherwise: whether it holds the stream, with the
    /// room's mode, `all` unless chosen, and the scope's start date
    /// (§FS-record.7, §FS-record.7.1). `split` says whether the account is
    /// split into sources by scope, whose name each unit then records
    /// (§AR-store.2.1). A mail scope holds no stream.
    pub fn of_scope(scope: &Scope, split: bool, stream: &StreamId, room: Option<&Room>) -> Self {
        let mut reading = Self::with_mode(None);
        reading.start_date = scope.start_date;
        reading.scope = split.then(|| scope.name.clone());
        let NetworkScope::Chat(chat) = &scope.network else {
            return reading.unheld();
        };
        let direct_kept = !chat.excluded.contains(stream);
        reading.held = match (&chat.selection, room) {
            (ChatSelection::Direct | ChatSelection::Both, None) => direct_kept,
            (ChatSelection::Rooms | ChatSelection::Both, Some(_)) => true,
            (ChatSelection::Named { direct, .. }, None) => direct.contains(stream) && direct_kept,
            (ChatSelection::Named { rooms, .. }, Some(r)) => rooms.contains(r),
            (ChatSelection::Direct, Some(_)) | (ChatSelection::Rooms, None) => false,
        };
        reading.mode = room.map(|r| chat.mode_of(r));
        reading
    }

    /// The same reading, with a start date (§FS-record.7).
    pub fn starting(mut self, date: CalendarDate) -> Self {
        self.start_date = Some(date);
        self
    }

    /// The same reading, with the account's own quiet period (§FS-names.1.5).
    pub fn quiet_for(mut self, quiet: Duration) -> Self {
        self.quiet = quiet;
        self
    }

    /// The same reading, held by the split account's scope `scope`
    /// (§FS-names.6).
    pub fn under(mut self, scope: ScopeName) -> Self {
        self.scope = Some(scope);
        self
    }

    /// The same reading, held by no declared scope (§FS-names.6).
    pub fn unheld(mut self) -> Self {
        self.held = false;
        self
    }

    /// The kind of unit the stream is cut into now: episodes in a direct
    /// conversation and in a room read `all`, exchanges in a room read
    /// `addressed` (§FS-names.1.5, §FS-names.1.6), and none in a room read
    /// `none` or a stream no scope holds, which reports nothing
    /// (§FS-record.7.1).
    pub fn cuts(&self) -> Option<UnitKind> {
        if !self.held {
            return None;
        }
        match self.mode {
            None | Some(AttentionMode::All) => Some(UnitKind::Episode),
            Some(AttentionMode::Addressed) => Some(UnitKind::Exchange),
            Some(AttentionMode::None) => None,
        }
    }

    /// Whether a source answers with the stream's units at all: a change to
    /// `none`, or one that leaves the stream in no scope, takes every unit of
    /// it out of the answer (§FS-names.6, §FS-record.4.1).
    pub fn answers(&self) -> bool {
        self.cuts().is_some()
    }

    /// Whether a message sent at `at` is on or after the start date, by its
    /// UTC calendar day (§FS-record.7).
    pub fn admits(&self, at: Timestamp) -> bool {
        self.start_date.is_none_or(|d| at.date() >= d)
    }
}

/// The time passed in, and how far the account vouches for quiet
/// (§FS-names.1.5, §AR-overview.4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// Now, by the actor's clock.
    pub now: Timestamp,
    /// The frontier Akoe vouches up to: a keeper's committed catch-up
    /// frontier under its lease, or a reader's last completed read; `None`
    /// where it vouches for nothing, as a keeper without its lease
    /// (§FS-record.3.2, §FS-record.1.2).
    pub vouched: Option<Timestamp>,
}

impl Moment {
    /// Now, vouched up to `vouched`.
    pub fn new(now: Timestamp, vouched: Option<Timestamp>) -> Self {
        Self { now, vouched }
    }

    /// Now, vouched up to now: a live keeper holding its lease, or a read that
    /// completes now.
    pub fn vouched_now(now: Timestamp) -> Self {
        Self::new(now, Some(now))
    }

    /// How far quiet counts: the frontier, never past now, since Akoe cannot
    /// vouch for the future (§FS-names.1.5).
    pub fn horizon(&self) -> Option<Timestamp> {
        self.vouched.map(|v| v.min(self.now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn each_mode_cuts_its_own_kind() {
        // §FS-record.7.1: `all` episodes, `addressed` exchanges, `none` nothing.
        assert_eq!(Reading::direct().cuts(), Some(UnitKind::Episode));
        assert_eq!(
            Reading::room(AttentionMode::All).cuts(),
            Some(UnitKind::Episode)
        );
        assert_eq!(
            Reading::room(AttentionMode::Addressed).cuts(),
            Some(UnitKind::Exchange)
        );
        assert!(!Reading::room(AttentionMode::None).answers());
        assert!(!Reading::direct().unheld().answers());
    }

    #[test]
    fn the_start_date_is_a_utc_day() {
        // §FS-record.7: a stream is cut only from its first message on or after the date.
        let r = Reading::direct().starting("2026-11-05".parse().unwrap());
        assert!(!r.admits(ts("2026-11-04T23:59:59Z")));
        assert!(r.admits(ts("2026-11-05T00:00:00Z")));
        assert!(Reading::direct().admits(ts("1999-01-01T00:00:00Z")));
    }

    #[test]
    fn a_scope_says_whether_it_holds_the_stream_and_in_which_mode() {
        // §FS-record.7.1: a room nobody chose for is read `all`; a direct chat may be excluded.
        use akoe_model::scope::{ChatScope, RoomMode, ScopeVersion};
        let busy = Room::WhatsApp {
            group: "B@g.us".into(),
        };
        let bot: StreamId = "15550123@s.whatsapp.net".parse().unwrap();
        let ana: StreamId = "15550142@s.whatsapp.net".parse().unwrap();
        let mut scope = Scope {
            name: "wa-rooms".parse().unwrap(),
            version: ScopeVersion(1),
            start_date: Some("2026-11-05".parse().unwrap()),
            owner: vec![],
            network: NetworkScope::Chat(ChatScope {
                selection: ChatSelection::Both,
                rooms: vec![RoomMode {
                    room: busy.clone(),
                    mode: AttentionMode::Addressed,
                }],
                excluded: vec![bot.clone()],
                edit_window_days: None,
            }),
        };
        let group: StreamId = "B@g.us".parse().unwrap();
        let r = Reading::of_scope(&scope, true, &group, Some(&busy));
        assert_eq!(r.cuts(), Some(UnitKind::Exchange));
        assert_eq!(r.scope.as_ref().map(ScopeName::as_str), Some("wa-rooms"));
        assert_eq!(r.start_date, scope.start_date);
        let r = Reading::of_scope(&scope, false, &ana, None);
        assert_eq!(
            (r.cuts(), r.mode, r.scope),
            (Some(UnitKind::Episode), None, None)
        );
        assert!(!Reading::of_scope(&scope, false, &bot, None).held);
        if let NetworkScope::Chat(c) = &mut scope.network {
            c.selection = ChatSelection::Named {
                direct: vec![ana.clone()],
                rooms: vec![],
            };
        }
        assert!(Reading::of_scope(&scope, false, &ana, None).held);
        assert!(!Reading::of_scope(&scope, false, &group, Some(&busy)).held);
    }

    #[test]
    fn quiet_counts_no_further_than_now() {
        // §FS-names.1.5: quiet counts only as far as Akoe can vouch.
        let now = ts("2026-12-02T09:00:00Z");
        let ahead = Moment::new(now, Some(ts("2026-12-02T10:00:00Z")));
        assert_eq!(ahead.horizon(), Some(now));
        assert_eq!(Moment::new(now, None).horizon(), None);
        assert_eq!(Moment::vouched_now(now).horizon(), Some(now));
    }
}
