//! Fake-clock fixtures for episodes (§FS-names.1.5), as §AR-testing.2 lists
//! them: every close and what prevents one, quiet counted only as far as Akoe
//! vouches, membership never revised, numbering continued, a closed unit
//! still reported, and only the newest unit carrying the reply descriptor.

mod fixture;

use akoe_model::message::TaskState;
use akoe_model::{Seal, SealReason, UnitKind};
use akoe_units::{Message, Placement, Reading, Recorded, Sealed, Stream, Unit};
use fixture::{ANA, Fx, OWNER, OWNER_B, n, t};

fn sealed(k: u32, at: &str) -> Unit {
    Unit {
        ordinal: n(k),
        kind: UnitKind::Episode,
        opened_at: t("11-20 10:00"),
        mode: None,
        scope: None,
        seal: Some(Seal {
            at: t(at),
            reason: SealReason::Closed,
        }),
    }
}

fn said(id: &str, at: &str, mine: bool, unit: u32) -> Recorded {
    Recorded {
        message: Message {
            id: id.parse().unwrap(),
            at: t(at),
            mine,
            addresses_owner: false,
            task: None,
            task_since: None,
            in_thread: false,
        },
        unit: Some(n(unit)),
    }
}

/// Ana's chat with `~1` and `~2` closed, and `~3` holding her question and
/// the owner's answer at 21:00, which is the last word.
fn after_the_owners_answer() -> Fx {
    let mut open = sealed(3, "11-30 00:00");
    open.seal = None;
    open.opened_at = t("12-01 20:30");
    let stream = Stream::load(
        vec![sealed(1, "11-21 09:00"), sealed(2, "11-25 09:00"), open],
        vec![
            said("q", "12-01 20:30", false, 3),
            said("a", "12-01 21:00", true, 3),
        ],
        vec![],
    )
    .unwrap();
    Fx::new(stream, Reading::direct())
}

fn closed(k: u32, at: &str) -> Option<Sealed> {
    Some(Sealed {
        unit: n(k),
        seal: Seal {
            at: t(at),
            reason: SealReason::Closed,
        },
    })
}

#[test]
fn the_first_message_opens_the_first_episode_whoever_writes_it() {
    // §FS-names.1.5: the stream's first message opens `~1`, whoever writes it.
    let mut fx = Fx::direct();
    let (_, cut) = fx.put(fx.m(OWNER, "12-01 08:00"));
    assert_eq!(cut.placement, Placement::Opened(n(1)));
    let opened = cut.opened.unwrap();
    assert_eq!(
        (opened.kind, opened.opened_at, opened.mode),
        (UnitKind::Episode, t("12-01 08:00"), None)
    );
    assert_eq!(fx.place(fx.m(ANA, "12-01 08:05")), Placement::Joined(n(1)));
}

#[test]
fn ana_at_08_59_joins_the_episode_and_at_09_01_opens_the_next() {
    // §FS-names.1.5 and §AR-crates.1's example: 12 quiet hours after 21:00 end at 09:00.
    let mut fx = after_the_owners_answer();
    let (_, cut) = fx.put(fx.m(ANA, "12-02 08:59"));
    assert_eq!((cut.placement, cut.sealed), (Placement::Joined(n(3)), None));

    let mut fx = after_the_owners_answer();
    let (id, cut) = fx.put(fx.m(ANA, "12-02 09:01"));
    assert_eq!(cut.placement, Placement::Opened(n(4)));
    assert_eq!(cut.sealed, closed(3, "12-02 09:00"));
    assert_eq!(fx.members(4), [id]);
    assert_eq!(fx.members(3).len(), 2);
}

#[test]
fn the_quiet_has_passed_once_its_full_period_has() {
    // §FS-names.1.5: the episode closes when 12 hours have passed since the last word.
    let mut fx = after_the_owners_answer();
    assert_eq!(fx.check("12-02 08:59:59"), None);
    assert_eq!(fx.check("12-02 09:00"), closed(3, "12-02 09:00"));
    assert_eq!(fx.check("12-02 10:00"), None, "a sealed unit seals once");
    assert!(fx.stream.open().is_none());
}

#[test]
fn a_check_long_after_the_close_seals_at_the_close() {
    // §FS-names.1.5: the seal is when the rule first held, not when Akoe looked.
    let mut fx = after_the_owners_answer();
    assert_eq!(fx.check("12-05 18:00"), closed(3, "12-02 09:00"));
}

#[test]
fn the_owners_reaction_on_the_last_message_is_the_last_word() {
    // §FS-names.1.5: the owner's last word may be a reaction on the last message.
    let mut fx = Fx::direct();
    let (q, _) = fx.put(fx.m(ANA, "12-01 20:00"));
    assert_eq!(fx.check("12-03 20:00"), None, "Ana had the last word");
    fx.react(&q, OWNER, "12-01 21:00");
    assert_eq!(
        fx.check("12-02 08:30"),
        None,
        "quiet runs from the reaction"
    );
    assert_eq!(fx.check("12-02 09:00"), closed(1, "12-02 09:00"));
}

#[test]
fn a_reaction_from_another_account_of_the_owners_counts() {
    // §FS-names.1.5 with §FS-names.4.2: a reaction is the owner's from any account.
    let mut fx = Fx::direct();
    let (q, _) = fx.put(fx.m(ANA, "12-01 20:00"));
    fx.react(&q, OWNER_B, "12-01 21:00");
    assert_eq!(fx.check("12-02 09:00"), closed(1, "12-02 09:00"));
}

#[test]
fn a_message_from_another_account_of_the_owners_is_the_last_word() {
    // §FS-names.1.5 with §FS-names.4.2: one of the owner's identities had the last word.
    let mut fx = Fx::direct();
    fx.put(fx.m(ANA, "12-01 20:00"));
    fx.put(fx.m(OWNER_B, "12-01 21:00"));
    assert_eq!(fx.check("12-02 09:00"), closed(1, "12-02 09:00"));
}

#[test]
fn a_reaction_on_an_earlier_message_is_not_the_last_word() {
    // §FS-names.1.5: only a reaction on the last message is the last word.
    let mut fx = Fx::direct();
    let (q1, _) = fx.put(fx.m(ANA, "12-01 20:00"));
    fx.put(fx.m(ANA, "12-01 20:05"));
    fx.react(&q1, OWNER, "12-01 21:00");
    assert_eq!(fx.check("12-04 21:00"), None);
}

#[test]
fn someone_elses_reaction_is_not_the_owners_last_word() {
    // §FS-names.1.5: only one of the owner's identities closes an episode.
    let mut fx = Fx::direct();
    let (q, _) = fx.put(fx.m(ANA, "12-01 20:00"));
    fx.react(&q, ANA, "12-01 21:00");
    assert_eq!(fx.check("12-04 21:00"), None);
}

#[test]
fn a_removed_reaction_no_longer_permits_a_close() {
    // §FS-names.1.5: the reaction must stand on the last message.
    let mut fx = Fx::direct();
    let (q, _) = fx.put(fx.m(ANA, "12-01 20:00"));
    fx.react(&q, OWNER, "12-01 21:00");
    fx.unreact(&q, OWNER, "12-01 21:30");
    assert_eq!(fx.check("12-04 21:00"), None);
}

#[test]
fn while_someone_else_has_the_last_word_the_episode_stays_open() {
    // §FS-names.1.5: quiet alone never closes an episode.
    let mut fx = Fx::direct();
    fx.put(fx.m(OWNER, "12-01 20:00"));
    fx.put(fx.m(ANA, "12-01 20:10"));
    assert_eq!(fx.check("12-30 00:00"), None);
    assert_eq!(fx.place(fx.m(ANA, "12-30 09:00")), Placement::Joined(n(1)));
}

#[test]
fn an_open_native_task_prevents_a_close() {
    // §FS-names.1.5: no native task in the episode is open, so a closed one carries none.
    let mut fx = Fx::direct();
    let (task, _) = fx.put(fx.m(ANA, "12-01 20:00").task(TaskState::Open));
    fx.put(fx.m(OWNER, "12-01 21:00"));
    assert_eq!(fx.check("12-03 21:00"), None);
    let (late, cut) = fx.put(fx.m(OWNER, "12-03 22:00"));
    assert_eq!(cut.placement, Placement::Joined(n(1)));
    // Resolved at 23:00, an hour after the owner's latest word: quiet runs from that word.
    fx.stream
        .set_task(&task, TaskState::Resolved, Some(t("12-03 23:00")));
    assert_eq!(fx.check("12-04 09:59"), None);
    assert_eq!(fx.check("12-04 10:00"), closed(1, "12-04 10:00"));
    assert_eq!(fx.unit_of(&late), Some(n(1)));
}

#[test]
fn a_task_resolved_after_the_quiet_closes_the_episode_when_resolved() {
    // §FS-names.1.5: all three conditions first hold when the task is resolved.
    let mut fx = Fx::direct();
    let (task, _) = fx.put(fx.m(ANA, "12-01 20:00").task(TaskState::Open));
    fx.put(fx.m(OWNER, "12-01 21:00"));
    assert!(
        fx.stream
            .set_task(&task, TaskState::Resolved, Some(t("12-02 12:00")))
    );
    assert_eq!(fx.check("12-02 11:00"), None);
    assert_eq!(fx.check("12-02 12:30"), closed(1, "12-02 12:00"));
}

#[test]
fn a_resolution_of_unknown_time_is_dated_by_the_quiet_and_a_repeat_keeps_the_time() {
    // §FS-names.1.5.1: "Where a resolution's time is unknown, the quiet's end dates it", and
    // a task's state read again as it stands moves no close.
    let mut fx = Fx::direct();
    let (task, _) = fx.put(fx.m(ANA, "12-01 20:00").task(TaskState::Open));
    fx.put(fx.m(OWNER, "12-01 21:00"));
    assert!(fx.stream.set_task(&task, TaskState::Resolved, None));
    assert_eq!(fx.check("12-04 21:00"), closed(1, "12-02 09:00"));
    let mut fx = Fx::direct();
    let (task, _) = fx.put(fx.m(ANA, "12-01 20:00").task(TaskState::Open));
    fx.put(fx.m(OWNER, "12-01 21:00"));
    fx.stream
        .set_task(&task, TaskState::Resolved, Some(t("12-02 12:00")));
    fx.stream.set_task(&task, TaskState::Resolved, None);
    assert_eq!(fx.check("12-04 21:00"), closed(1, "12-02 12:00"));
}

#[test]
fn a_message_delivered_after_downtime_joins_the_open_episode() {
    // §FS-names.1.5's example: the keeper vouched only to 22:00, so Ana's 10:30 joins `~3`.
    let mut fx = after_the_owners_answer();
    fx.freeze(Some("12-01 22:00"));
    assert_eq!(fx.check("12-02 11:00"), None);
    let (id, cut) = fx.put_at(fx.m(ANA, "12-02 10:30"), "12-02 11:00");
    assert_eq!((cut.placement, cut.sealed), (Placement::Joined(n(3)), None));
    assert_eq!(fx.unit_of(&id), Some(n(3)));
}

#[test]
fn a_keeper_without_its_lease_closes_nothing() {
    // §FS-names.1.5, as §AR-overview.4.1's example: a commit before the lease cannot close.
    let mut fx = Fx::direct();
    fx.put(fx.m(ANA, "12-01 19:00"));
    fx.put(fx.m(OWNER, "12-01 20:00"));
    fx.freeze(None);
    let (_, cut) = fx.put_at(fx.m(ANA, "12-01 23:00"), "12-02 10:00");
    assert_eq!((cut.placement, cut.sealed), (Placement::Joined(n(1)), None));
    assert_eq!(fx.check("12-05 10:00"), None);
}

#[test]
fn a_frontier_past_the_quiet_closes_before_a_late_message() {
    // §FS-names.1.5: once Akoe vouches past the quiet, the next message opens the next episode.
    let mut fx = after_the_owners_answer();
    fx.freeze(Some("12-02 11:00"));
    let (_, cut) = fx.put_at(fx.m(ANA, "12-02 10:30"), "12-02 11:00");
    assert_eq!(cut.placement, Placement::Opened(n(4)));
    assert_eq!(cut.sealed, closed(3, "12-02 09:00"));
}

#[test]
fn quiet_never_counts_past_now() {
    // §FS-names.1.5: Akoe cannot vouch for quiet it has not lived through.
    let mut fx = after_the_owners_answer();
    fx.freeze(Some("12-03 00:00"));
    assert_eq!(fx.check("12-02 08:00"), None);
}

#[test]
fn membership_is_recorded_once_and_never_revised() {
    // §FS-names.1.5: a message's membership is recorded once and never revised or cleared.
    let mut fx = after_the_owners_answer();
    let msg = fx.m(ANA, "12-02 08:59");
    let (id, _) = fx.put(msg.clone());
    assert_eq!(fx.check("12-02 21:00"), None, "Ana had the last word");
    let (_, again) = fx.put_at(msg, "12-03 09:00");
    assert_eq!(again.placement, Placement::Known);
    assert!(again.joins.is_empty() && again.sealed.is_none());
    assert_eq!(fx.unit_of(&id), Some(n(3)));
}

#[test]
fn a_sealed_episode_takes_no_late_member() {
    // §FS-names.1.5: the first message after a close opens the next episode.
    let mut fx = after_the_owners_answer();
    assert_eq!(fx.check("12-02 09:30"), closed(3, "12-02 09:00"));
    let (id, cut) = fx.put_at(fx.m(ANA, "12-02 08:30"), "12-02 09:40");
    assert_eq!(cut.placement, Placement::Opened(n(4)));
    assert_eq!(fx.unit_of(&id), Some(n(4)));
    assert_eq!(fx.members(3).len(), 2);
}

#[test]
fn numbering_continues_from_the_last_unit() {
    // §FS-names.1.5: ordinals are issued and never changed or reused.
    let stream = Stream::load(vec![sealed(7, "11-30 12:00")], vec![], vec![]).unwrap();
    let mut fx = Fx::new(stream, Reading::direct());
    let (_, cut) = fx.put(fx.m(ANA, "12-01 09:00"));
    assert_eq!(cut.placement, Placement::Opened(n(8)));
    let chat = "15550142@s.whatsapp.net".parse().unwrap();
    let key = cut.opened.unwrap().key(&chat).to_string();
    assert_eq!(key, "15550142@s.whatsapp.net~8");
}

#[test]
fn a_closed_episode_stays_reported_and_only_the_newest_carries_the_descriptor() {
    // §FS-names.1.5 and §FS-record.4.1: a close never stops reporting a unit.
    let mut fx = after_the_owners_answer();
    assert!(fx.stream.carries_descriptor(n(3)));
    fx.check("12-02 09:00");
    assert_eq!(fx.stream.reported(&fx.reading), [n(1), n(2), n(3)]);
    assert!(
        fx.stream.carries_descriptor(n(3)),
        "the newest unit, though closed"
    );
    fx.put(fx.m(ANA, "12-02 09:30"));
    assert_eq!(fx.stream.reported(&fx.reading), [n(1), n(2), n(3), n(4)]);
    assert!(fx.stream.carries_descriptor(n(4)));
    assert!(
        !fx.stream.carries_descriptor(n(3)),
        "older units are copy-only"
    );
}

#[test]
fn the_account_may_set_another_quiet_period() {
    // §FS-names.1.5: 12 hours unless the account sets another.
    let mut fx = Fx::direct();
    fx.reading = Reading::direct().quiet_for(std::time::Duration::from_secs(2 * 3600));
    fx.put(fx.m(ANA, "12-01 20:00"));
    fx.put(fx.m(OWNER, "12-01 21:00"));
    assert_eq!(fx.place(fx.m(ANA, "12-01 23:01")), Placement::Opened(n(2)));
}

#[test]
fn a_late_message_that_is_older_than_the_last_word_does_not_move_it() {
    // §FS-names.1.5: the last word is the newest message, by when it was sent.
    let mut fx = Fx::direct();
    fx.put(fx.m(ANA, "12-01 20:00"));
    fx.put(fx.m(OWNER, "12-01 21:00"));
    let (_, cut) = fx.put_at(fx.m(ANA, "12-01 20:30"), "12-01 21:10");
    assert_eq!(cut.placement, Placement::Joined(n(1)));
    assert_eq!(fx.check("12-02 09:00"), closed(1, "12-02 09:00"));
}
