//! A fake clock over a scripted stream, for the cutter's fixtures
//! (§AR-testing.2).
//!
//! A message is built from the native ids an adapter would report: its author,
//! whom its mentions target, and which message it replies to or quotes, with
//! that message's author. Each is delivered at its own time unless a fixture
//! says otherwise, and the account vouches up to each delivery, as a keeper
//! holding its lease does, unless a fixture freezes the frontier. The people
//! are synthetic, with 1555 numbers (§FS-privacy.3).

#![allow(dead_code)]

use std::cell::Cell;

use akoe_model::message::{
    Addressing, Attachments, ObservedMessage, Quoted, Reaction, TaskState, ThreadMark,
};
use akoe_model::{AttentionMode, NativeId, PersonId, Timestamp, UnitOrdinal};
use akoe_units::{Cut, Moment, Owner, Placement, Reading, Sealed, Stream};

/// The owner, on the account the stream is read from.
pub const OWNER: &str = "+15550100";
/// The owner again, on another account (§FS-names.4.2).
pub const OWNER_B: &str = "+15550101";
/// Ana, the contact of the direct chat.
pub const ANA: &str = "+15550142";
/// Bo, a member of the group.
pub const BO: &str = "+15550151";
/// Cy, another member of the group.
pub const CY: &str = "+15550152";

/// `"12-01 21:00"` or `"12-01 21:00:30"`, in 2026, UTC.
pub fn t(s: &str) -> Timestamp {
    let (day, clock) = s.split_once(' ').expect("MM-DD HH:MM");
    let clock = if clock.len() == 5 {
        format!("{clock}:00")
    } else {
        clock.to_owned()
    };
    format!("2026-{day}T{clock}Z").parse().expect("a time")
}

/// Ordinal `k`.
pub fn n(k: u32) -> UnitOrdinal {
    UnitOrdinal::new(k).expect("an ordinal")
}

/// A person's native id.
pub fn p(s: &str) -> PersonId {
    s.parse().expect("a person id")
}

/// A message under construction.
#[derive(Debug, Clone)]
pub struct Msg(pub ObservedMessage);

impl Msg {
    /// Its native id.
    pub fn id(&self) -> NativeId {
        self.0.native_id.clone()
    }

    /// A native mention of `who`.
    pub fn mention(mut self, who: &str) -> Self {
        self.0.addressing.mentions.push(p(who));
        self
    }

    /// A native reply to, or quote of, `message`, written by `author`.
    pub fn reply(mut self, message: &NativeId, author: &str) -> Self {
        self.0.addressing.refers_to = Some(Quoted {
            message: message.clone(),
            author: p(author),
        });
        self
    }

    /// A native task on it.
    pub fn task(mut self, state: TaskState) -> Self {
        self.0.task = Some(state);
        self
    }

    /// Marked as a native thread's root (§FS-names.1.5).
    pub fn root(mut self) -> Self {
        self.0.thread_mark = Some(ThreadMark::Root(self.id()));
        self
    }

    /// Marked as a thread reply also shown in the channel (§FS-names.1.5).
    pub fn broadcast(mut self, thread: &NativeId) -> Self {
        self.0.thread_mark = Some(ThreadMark::Broadcast(thread.clone()));
        self
    }

    /// Words, which the cutter never reads.
    pub fn words(mut self, w: &str) -> Self {
        self.0.words = Some(w.to_owned());
        self
    }
}

/// How far the fixture's account vouches.
#[derive(Debug, Clone, Copy)]
enum Frontier {
    /// Up to each delivery: a keeper holding its lease.
    Follows,
    /// Fixed: a frontier that stopped, or none at all.
    Fixed(Option<Timestamp>),
}

/// A stream, its reading, the owner and a fake clock.
pub struct Fx {
    /// The stream's records.
    pub stream: Stream,
    /// How it is read now.
    pub reading: Reading,
    /// The owner's identities on every account.
    pub owner: Owner,
    frontier: Frontier,
    next: Cell<u32>,
}

impl Fx {
    /// A fixture reading `stream` with `reading`.
    pub fn new(stream: Stream, reading: Reading) -> Self {
        Self {
            stream,
            reading,
            owner: Owner::new(vec![p(OWNER), p(OWNER_B)]),
            frontier: Frontier::Follows,
            next: Cell::new(1),
        }
    }

    /// Ana's direct chat, cut into episodes.
    pub fn direct() -> Self {
        Self::new(Stream::new(), Reading::direct())
    }

    /// A group read in `mode`.
    pub fn room(mode: AttentionMode) -> Self {
        Self::new(Stream::new(), Reading::room(mode))
    }

    /// A plain message of `author`'s sent at `at`.
    pub fn m(&self, author: &str, at: &str) -> Msg {
        let k = self.next.get();
        self.next.set(k + 1);
        Msg(ObservedMessage {
            native_id: format!("m{k}").parse().expect("an id"),
            author: p(author),
            author_name: None,
            sent_at: t(at),
            received_at: None,
            words: None,
            attachments: Attachments::Unknown,
            addressing: Addressing::default(),
            task: None,
            thread_mark: None,
            recipients: None,
        })
    }

    /// Records `msg`, delivered when it was sent.
    pub fn put(&mut self, msg: Msg) -> (NativeId, Cut) {
        let now = msg.0.sent_at;
        self.deliver(msg, now)
    }

    /// Records `msg`, delivered at `now`.
    pub fn put_at(&mut self, msg: Msg, now: &str) -> (NativeId, Cut) {
        self.deliver(msg, t(now))
    }

    fn deliver(&mut self, msg: Msg, now: Timestamp) -> (NativeId, Cut) {
        let id = msg.id();
        let message = self.owner.message(&msg.0);
        let at = self.moment(now);
        let cut = self.stream.record(message, &self.reading, at);
        (id, cut)
    }

    /// Records `msg` and returns where it went.
    pub fn place(&mut self, msg: Msg) -> Placement {
        self.put(msg).1.placement
    }

    /// The moment at `now`, vouched as the fixture's frontier says.
    pub fn moment(&self, now: Timestamp) -> Moment {
        match self.frontier {
            Frontier::Follows => Moment::vouched_now(now),
            Frontier::Fixed(v) => Moment::new(now, v),
        }
    }

    /// Stops the frontier at `at`, or takes it away.
    pub fn freeze(&mut self, at: Option<&str>) {
        self.frontier = Frontier::Fixed(at.map(t));
    }

    /// Lets the frontier follow each delivery again.
    pub fn follow(&mut self) {
        self.frontier = Frontier::Follows;
    }

    /// `who` reacts on `on` at `at`.
    pub fn react(&mut self, on: &NativeId, who: &str, at: &str) {
        self.reaction(on, who, at, true);
    }

    /// `who` removes the reaction on `on` at `at`.
    pub fn unreact(&mut self, on: &NativeId, who: &str, at: &str) {
        self.reaction(on, who, at, false);
    }

    fn reaction(&mut self, on: &NativeId, who: &str, at: &str, added: bool) {
        let r = Reaction {
            author: p(who),
            on: on.clone(),
            emoji: "👍".into(),
            added,
            at: t(at),
        };
        self.stream.react(&r, &self.owner);
    }

    /// Asks the cutter at `now` whether the open unit seals.
    pub fn check(&mut self, now: &str) -> Option<Sealed> {
        let at = self.moment(t(now));
        self.stream.check(&self.reading, at)
    }

    /// The members of unit `k`, in recording order.
    pub fn members(&self, k: u32) -> Vec<NativeId> {
        self.stream.members(n(k)).map(|m| m.id.clone()).collect()
    }

    /// The unit `id` joined, if any.
    pub fn unit_of(&self, id: &NativeId) -> Option<UnitOrdinal> {
        self.stream.get(id).and_then(|r| r.unit)
    }
}
