//! Fake-clock fixtures for what bounds a cut: the scope's start date
//! (§FS-record.7), a native thread's root and broadcast replies
//! (§FS-names.1.5), and the forced seal of a change of attention mode or of
//! scope, which is not a natural close (§FS-names.6, §FS-names.1.6).

mod fixture;

use akoe_model::{AttentionMode, ScopeName, Seal, SealReason, UnitKind};
use akoe_units::{Placement, Reading, Sealed};
use fixture::{ANA, BO, CY, Fx, OWNER, n, t};

fn forced(k: u32, at: &str, reason: SealReason) -> Option<Sealed> {
    Some(Sealed {
        unit: n(k),
        seal: Seal { at: t(at), reason },
    })
}

#[test]
fn a_stream_is_cut_only_from_its_first_message_on_or_after_the_start_date() {
    // §FS-record.7: no episode or exchange reaches back before the start date.
    let mut fx = Fx::direct();
    fx.reading = Reading::direct().starting("2026-11-05".parse().unwrap());
    let (old, cut) = fx.put(fx.m(ANA, "11-04 23:59"));
    assert_eq!(cut.placement, Placement::BeforeStart);
    let (first, cut) = fx.put(fx.m(ANA, "11-05 00:00"));
    assert_eq!(cut.placement, Placement::Opened(n(1)));
    let (late, cut) = fx.put_at(fx.m(ANA, "11-01 08:00"), "11-05 00:10");
    assert_eq!(
        cut.placement,
        Placement::BeforeStart,
        "history delivered late"
    );
    assert_eq!(fx.members(1), [first]);
    assert_eq!((fx.unit_of(&old), fx.unit_of(&late)), (None, None));
}

#[test]
fn an_answer_never_brings_in_a_message_before_the_start_date() {
    // §FS-record.7 with §FS-names.1.6: a message before the date is given no unit at all.
    let mut fx = Fx::room(AttentionMode::Addressed);
    fx.reading = fx.reading.clone().starting("2026-11-05".parse().unwrap());
    let (bo, _) = fx.put(fx.m(BO, "11-05 10:00").mention(OWNER));
    let (old, _) = fx.put_at(fx.m(CY, "11-04 10:00"), "11-05 10:05");
    let (answer, _) = fx.put(fx.m(OWNER, "11-05 10:20"));
    assert_eq!(fx.members(1), [bo, answer]);
    assert_eq!(fx.unit_of(&old), None);
}

#[test]
fn a_native_threads_root_and_broadcast_reply_join_no_unit_of_the_channel() {
    // §FS-names.1.5: they belong to their thread alone, never to an episode as well.
    let mut fx = Fx::room(AttentionMode::All);
    let (first, _) = fx.put(fx.m(BO, "12-01 09:00"));
    let root = fx.m(CY, "12-01 09:10").root();
    let thread = root.id();
    assert_eq!(fx.put(root).1.placement, Placement::InThread);
    let reply = fx.m(BO, "12-01 09:20").broadcast(&thread);
    assert_eq!(fx.put(reply).1.placement, Placement::InThread);
    assert_eq!(fx.members(1), [first]);
}

#[test]
fn a_thread_reply_shown_in_the_channel_neither_answers_nor_breaks_quiet() {
    // §FS-names.1.5: the episode's last word and quiet are its own members'.
    let mut fx = Fx::room(AttentionMode::All);
    fx.put(fx.m(BO, "12-01 09:00"));
    fx.put(fx.m(OWNER, "12-01 10:00"));
    let root = fx.m(CY, "12-01 09:30").root();
    let thread = root.id();
    fx.put(root);
    fx.put(fx.m(CY, "12-01 18:00").broadcast(&thread));
    let sealed = fx.check("12-01 22:00").map(|s| s.seal);
    assert_eq!(sealed.map(|s| s.at), Some(t("12-01 22:00")));
}

#[test]
fn switching_a_group_from_all_to_addressed_seals_its_episode_by_force() {
    // §FS-names.6's example: `~5` seals still waiting on the owner, and a mention opens `~6`.
    let mut fx = Fx::room(AttentionMode::All);
    for k in 1..5 {
        let at = format!("11-{:02} 09:00", 10 + k);
        fx.put(fx.m(OWNER, &at));
        fx.check(&format!("11-{:02} 21:00", 10 + k));
    }
    let (question, cut) = fx.put(fx.m(BO, "12-01 09:00"));
    assert_eq!(cut.placement, Placement::Opened(n(5)));
    fx.reading = Reading::room(AttentionMode::Addressed);
    assert_eq!(
        fx.check("12-01 12:00"),
        forced(5, "12-01 12:00", SealReason::Mode)
    );
    assert!(
        !fx.stream
            .unit(n(5))
            .unwrap()
            .seal
            .unwrap()
            .reason
            .is_natural()
    );
    assert_eq!(fx.stream.members(n(5)).last().unwrap().id, question);
    assert!(
        fx.stream.reported(&fx.reading).contains(&n(5)),
        "still waiting"
    );
    assert_eq!(fx.place(fx.m(CY, "12-01 12:30")), Placement::Outside);
    let (_, cut) = fx.put(fx.m(CY, "12-01 13:00").mention(OWNER));
    assert_eq!(cut.placement, Placement::Opened(n(6)));
    let opened = cut.opened.unwrap();
    assert_eq!(
        (opened.kind, opened.mode),
        (UnitKind::Exchange, Some(AttentionMode::Addressed))
    );
}

#[test]
fn switching_from_addressed_to_all_seals_the_exchange_and_the_next_message_opens_an_episode() {
    // §FS-names.1.6: a change of the room's attention mode seals the open unit; numbering goes on.
    let mut fx = Fx::room(AttentionMode::Addressed);
    fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (waiting, _) = fx.put(fx.m(CY, "12-01 10:03"));
    fx.reading = Reading::room(AttentionMode::All);
    let (_, cut) = fx.put(fx.m(CY, "12-01 10:30"));
    assert_eq!(cut.sealed, forced(1, "12-01 10:30", SealReason::Mode));
    assert_eq!(
        fx.stream.reported(&fx.reading),
        [n(1), n(2)],
        "Bo still waits"
    );
    assert_eq!(cut.placement, Placement::Opened(n(2)));
    assert_eq!(cut.opened.unwrap().kind, UnitKind::Episode);
    assert_eq!(fx.unit_of(&waiting), None, "never brought in");
}

#[test]
fn a_change_to_none_takes_every_unit_of_the_room_out_of_the_answer() {
    // §FS-names.1.6 and §FS-names.6: `none` reports nothing, and numbering continues after it.
    let mut fx = Fx::room(AttentionMode::All);
    fx.put(fx.m(BO, "12-01 09:00"));
    fx.reading = Reading::room(AttentionMode::None);
    assert_eq!(
        fx.check("12-01 10:00"),
        forced(1, "12-01 10:00", SealReason::Mode)
    );
    assert!(fx.stream.reported(&fx.reading).is_empty());
    assert_eq!(fx.place(fx.m(BO, "12-01 11:00")), Placement::Unread);
    fx.reading = Reading::room(AttentionMode::All);
    assert_eq!(fx.stream.reported(&fx.reading), [n(1)]);
    assert_eq!(fx.place(fx.m(BO, "12-01 12:00")), Placement::Opened(n(2)));
}

#[test]
fn a_change_of_scope_seals_the_open_unit_as_scope() {
    // §FS-names.6: a change of scope seals the open unit, and the ordinals continue.
    let direct: ScopeName = "wa-direct".parse().unwrap();
    let rooms: ScopeName = "wa-rooms".parse().unwrap();
    let mut fx = Fx::room(AttentionMode::All);
    fx.reading = Reading::room(AttentionMode::All).under(direct);
    fx.put(fx.m(BO, "12-01 09:00"));
    fx.reading = Reading::room(AttentionMode::All).under(rooms.clone());
    assert_eq!(
        fx.check("12-01 10:00"),
        forced(1, "12-01 10:00", SealReason::Scope)
    );
    assert_eq!(
        fx.stream.reported(&fx.reading),
        [n(1)],
        "the new source reports it"
    );
    let (_, cut) = fx.put(fx.m(BO, "12-01 11:00"));
    assert_eq!(cut.opened.unwrap().scope, Some(rooms));
}

#[test]
fn a_change_that_leaves_the_stream_in_no_scope_takes_its_units_out() {
    // §FS-names.6: a change that leaves the stream in no scope takes its units out of the answer.
    let mut fx = Fx::direct();
    fx.put(fx.m(ANA, "12-01 09:00"));
    fx.reading = Reading::direct().unheld();
    let (_, cut) = fx.put(fx.m(ANA, "12-01 10:00"));
    assert_eq!(cut.sealed, forced(1, "12-01 10:00", SealReason::Scope));
    assert_eq!(cut.placement, Placement::Unread);
    assert!(fx.stream.reported(&fx.reading).is_empty());
}

#[test]
fn a_close_that_already_held_is_natural_not_forced() {
    // §FS-names.1.5 with §FS-names.6: the natural close is recorded at the time it held.
    let mut fx = Fx::direct();
    fx.put(fx.m(ANA, "12-01 08:00"));
    fx.put(fx.m(OWNER, "12-01 09:00"));
    fx.reading = Reading::direct().unheld();
    let sealed = fx.check("12-02 10:00").unwrap();
    assert_eq!(
        (sealed.seal.at, sealed.seal.reason),
        (t("12-01 21:00"), SealReason::Closed)
    );
}

#[test]
fn left_out_traffic_is_still_recorded() {
    // §FS-names.1.6: messages no exchange holds are still recorded, so they advance the generation.
    let mut fx = Fx::room(AttentionMode::Addressed);
    fx.reading = fx.reading.clone().starting("2026-11-05".parse().unwrap());
    let outside = fx.m(CY, "12-01 09:00");
    let early = fx.m(CY, "11-01 09:00");
    let opener = fx.m(BO, "12-01 10:02").mention(OWNER);
    let waiting = fx.m(CY, "12-01 10:03");
    let mut kept = Vec::new();
    for msg in [outside, early, opener, waiting] {
        kept.push(fx.put(msg).0);
    }
    let ids: Vec<_> = fx
        .stream
        .messages()
        .iter()
        .map(|r| r.message.id.clone())
        .collect();
    assert_eq!(ids, kept, "every message kept, in recording order");
    let units: Vec<_> = fx.stream.messages().iter().map(|r| r.unit).collect();
    assert_eq!(units, [None, None, Some(n(1)), None]);
}
