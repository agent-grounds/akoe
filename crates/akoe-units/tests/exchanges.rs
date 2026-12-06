//! Fake-clock fixtures for exchanges in a room read `addressed`
//! (§FS-names.1.6), as §AR-testing.2 lists them: the projector trace, members
//! never removed, a second answer bringing in the room since the first,
//! traffic between exchanges never joining, one exchange open per room, the
//! seal on quiet within the exchange, and a late reaction as the answer.

mod fixture;

use akoe_model::message::TaskState;
use akoe_model::{AttentionMode, Seal, SealReason, UnitKind};
use akoe_units::{Join, Placement, Sealed};
use fixture::{BO, CY, Fx, OWNER, OWNER_B, n, t};

fn closed(k: u32, at: &str) -> Option<Sealed> {
    Some(Sealed {
        unit: n(k),
        seal: Seal {
            at: t(at),
            reason: SealReason::Closed,
        },
    })
}

fn addressed() -> Fx {
    Fx::room(AttentionMode::Addressed)
}

#[test]
fn the_projector_trace() {
    // §FS-names.1.6's example: Bo, Cy before the answer, the owner, then football.
    let mut fx = addressed();
    let (bo, cut) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    assert_eq!(cut.placement, Placement::Opened(n(1)));
    assert_eq!(cut.opened.unwrap().kind, UnitKind::Exchange);
    let (cy, cut) = fx.put(fx.m(CY, "12-01 10:03"));
    assert_eq!(cut.placement, Placement::Waiting(n(1)));
    let (answer, cut) = fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    assert_eq!(cut.placement, Placement::Joined(n(1)));
    let joins = vec![
        Join {
            message: cy.clone(),
            unit: n(1),
        },
        Join {
            message: answer.clone(),
            unit: n(1),
        },
    ];
    assert_eq!(
        cut.joins, joins,
        "Cy's message comes before the owner's answer"
    );
    let mut football = Vec::new();
    for at in ["12-01 10:25", "12-01 13:00", "12-01 18:00", "12-01 22:15"] {
        let (id, cut) = fx.put(fx.m(CY, at));
        assert_eq!(cut.placement, Placement::Waiting(n(1)));
        football.push(id);
    }
    assert_eq!(fx.members(1), [bo, cy, answer]);
    assert_eq!(fx.check("12-01 22:19"), None);
    assert_eq!(fx.check("12-01 22:20"), closed(1, "12-01 22:20"));
    let (late, cut) = fx.put(fx.m(BO, "12-01 22:30"));
    assert_eq!((cut.placement, cut.sealed), (Placement::Outside, None));
    football.push(late);
    assert!(football.iter().all(|id| fx.unit_of(id).is_none()));
}

#[test]
fn a_second_mention_before_the_answer_joins_the_same_exchange() {
    // §FS-names.1.6: a message that addresses the owner before the exchange seals joins it.
    let mut fx = addressed();
    fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (_, cut) = fx.put(fx.m(BO, "12-01 10:10").mention(OWNER));
    assert_eq!((cut.placement, cut.opened), (Placement::Joined(n(1)), None));
}

#[test]
fn one_exchange_is_open_per_room() {
    // §FS-names.1.6: Cy's mention joins Bo's open exchange rather than opening another.
    let mut fx = addressed();
    fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    assert_eq!(
        fx.place(fx.m(CY, "12-01 10:05").mention(OWNER_B)),
        Placement::Joined(n(1))
    );
    assert_eq!(fx.stream.units().len(), 1);
}

#[test]
fn a_second_answer_brings_in_the_room_since_the_first() {
    // §FS-names.1.6's example: Bo replies at 10:22, the owner again at 10:40.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (cy, _) = fx.put(fx.m(CY, "12-01 10:03"));
    let (a1, _) = fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    let (bo2, cut) = fx.put(fx.m(BO, "12-01 10:22").reply(&a1, OWNER));
    assert_eq!(cut.placement, Placement::Joined(n(1)));
    let (f1, _) = fx.put(fx.m(CY, "12-01 10:25"));
    let (f2, _) = fx.put(fx.m(BO, "12-01 10:35"));
    let (a2, cut) = fx.put(fx.m(OWNER, "12-01 10:40").reply(&bo2, BO));
    let brought: Vec<_> = cut.joins.iter().map(|j| j.message.clone()).collect();
    assert_eq!(brought, [f1.clone(), f2.clone(), a2.clone()]);
    assert_eq!(fx.members(1), [bo, cy, a1, bo2, f1, f2, a2]);
}

#[test]
fn past_the_answer_only_native_addressing_joins() {
    // §FS-names.1.6: past the owner's latest answer only native addressing brings a message in.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (a1, _) = fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    assert_eq!(fx.place(fx.m(CY, "12-01 10:30")), Placement::Waiting(n(1)));
    assert_eq!(
        fx.place(fx.m(CY, "12-01 10:31").reply(&a1, OWNER)),
        Placement::Joined(n(1))
    );
    assert_eq!(
        fx.place(fx.m(BO, "12-01 10:32").mention(OWNER)),
        Placement::Joined(n(1))
    );
}

#[test]
fn members_are_never_removed() {
    // §FS-names.1.6: a message, once a member, is never removed.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (cy, _) = fx.put(fx.m(CY, "12-01 10:03"));
    fx.put(fx.m(OWNER, "12-01 10:20"));
    let before = fx.members(1);
    fx.put(fx.m(CY, "12-01 10:30"));
    fx.check("12-01 22:20");
    fx.put(fx.m(BO, "12-02 09:00").mention(OWNER));
    fx.put(fx.m(OWNER, "12-02 09:10"));
    assert_eq!(fx.members(1), before);
    assert_eq!((fx.unit_of(&bo), fx.unit_of(&cy)), (Some(n(1)), Some(n(1))));
}

#[test]
fn traffic_between_exchanges_never_joins_the_next() {
    // §FS-names.1.6: no message recorded before the exchange opened ever joins it.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    assert_eq!(fx.check("12-01 22:20"), closed(1, "12-01 22:20"));
    let (between, _) = fx.put(fx.m(CY, "12-01 23:00"));
    let (cy, cut) = fx.put(fx.m(CY, "12-02 08:00").mention(OWNER));
    assert_eq!(cut.placement, Placement::Opened(n(2)));
    let (chat, _) = fx.put(fx.m(BO, "12-02 08:05"));
    let (answer, _) = fx.put(fx.m(OWNER, "12-02 08:30").reply(&cy, CY));
    assert_eq!(
        fx.members(2),
        [cy, chat, answer],
        "the span starts at its opening"
    );
    assert_eq!(fx.unit_of(&between), None);
}

#[test]
fn chatter_before_an_exchange_opens_stays_out_of_its_first_answer() {
    // §FS-names.1.6: the exchange holds its opening message and what follows it.
    let mut fx = addressed();
    let (early, cut) = fx.put(fx.m(CY, "12-01 09:00"));
    assert_eq!(cut.placement, Placement::Outside);
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (answer, _) = fx.put(fx.m(OWNER, "12-01 10:20"));
    assert_eq!(fx.members(1), [bo, answer]);
    assert_eq!(fx.unit_of(&early), None);
}

#[test]
fn the_exchange_seals_on_its_own_quiet_while_the_room_keeps_talking() {
    // §FS-names.1.6: quiet in the whole room is never needed.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    let mut sealed = None;
    for half_hours in 1..30u32 {
        let at =
            t("12-01 10:20").plus(std::time::Duration::from_secs(1800 * u64::from(half_hours)));
        let clock = at.to_string();
        let msg = fx.m(CY, &format!("{} {}", &clock[5..10], &clock[11..16]));
        let (_, cut) = fx.put(msg);
        sealed = sealed.or(cut.sealed);
    }
    assert_eq!(sealed, closed(1, "12-01 22:20"));
}

#[test]
fn a_message_joining_restarts_the_quiet() {
    // §FS-names.1.6: the quiet passes with no message joining the exchange.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (a1, _) = fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    let (bo2, _) = fx.put(fx.m(BO, "12-01 20:00").reply(&a1, OWNER));
    assert_eq!(fx.check("12-01 22:20"), None, "Bo has the last word");
    fx.put(fx.m(OWNER, "12-01 21:00").reply(&bo2, BO));
    assert_eq!(fx.check("12-02 08:59"), None);
    assert_eq!(fx.check("12-02 09:00"), closed(1, "12-02 09:00"));
}

#[test]
fn an_exchange_answered_only_by_a_late_reaction_seals_a_quiet_period_after_it() {
    // §FS-names.1.6: quiet runs from the later of the last member and the owner's reaction on it.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    fx.put(fx.m(CY, "12-01 11:00"));
    assert_eq!(fx.check("12-01 22:02"), None, "no answer yet");
    fx.react(&bo, OWNER, "12-01 15:00");
    assert_eq!(
        fx.check("12-01 22:02"),
        None,
        "not 12 hours after its last member"
    );
    assert_eq!(fx.check("12-02 03:00"), closed(1, "12-02 03:00"));
    assert_eq!(fx.members(1), [bo], "a reaction brings in nothing");
}

#[test]
fn an_open_task_among_its_members_prevents_the_seal() {
    // §FS-names.1.6: no native task among its members is open.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER).task(TaskState::Open));
    fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    assert_eq!(fx.check("12-03 10:20"), None);
}

#[test]
fn an_open_task_outside_the_exchange_does_not_hold_it() {
    // §FS-names.1.6: the close rule is applied to its members rather than to the room.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    fx.put(fx.m(CY, "12-01 10:30").task(TaskState::Open));
    assert_eq!(fx.check("12-01 22:20"), closed(1, "12-01 22:20"));
}

#[test]
fn quiet_in_an_exchange_counts_only_as_far_as_akoe_vouches() {
    // §FS-names.1.6: the quiet period has passed as far as Akoe can vouch.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (a1, _) = fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    fx.freeze(Some("12-01 12:00"));
    assert_eq!(fx.check("12-02 09:00"), None);
    let (_, cut) = fx.put_at(fx.m(BO, "12-01 23:00").reply(&a1, OWNER), "12-02 09:00");
    assert_eq!((cut.placement, cut.sealed), (Placement::Joined(n(1)), None));
}

#[test]
fn the_owners_message_with_no_exchange_open_joins_nothing() {
    // §FS-names.1.6: an exchange opens only on a message that addresses the owner natively.
    let mut fx = addressed();
    let (own, cut) = fx.put(fx.m(OWNER, "12-01 10:00"));
    assert_eq!((cut.placement, cut.opened), (Placement::Outside, None));
    let (self_quote, cut) = fx.put(fx.m(OWNER_B, "12-01 10:01").reply(&own, OWNER));
    assert_eq!(
        cut.placement,
        Placement::Outside,
        "the owner never opens one"
    );
    assert!(fx.stream.units().is_empty());
    assert_eq!(fx.unit_of(&self_quote), None);
}

#[test]
fn a_quote_of_the_owners_message_opens_an_exchange() {
    // §FS-names.1.6: a native quote of one of the owner's messages addresses the owner.
    let mut fx = addressed();
    let (own, _) = fx.put(fx.m(OWNER, "12-01 10:00"));
    assert_eq!(
        fx.place(fx.m(BO, "12-02 09:00").reply(&own, OWNER)),
        Placement::Opened(n(1))
    );
}
