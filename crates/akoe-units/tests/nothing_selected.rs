//! Every message that must select nothing in a room read `addressed`
//! (§FS-names.1.6), proved with a fake clock before any live trace, as
//! §AR-testing.2 and §FS-names.1.6 ask: a mention of another member, a reply
//! to a non-owner's message, two non-owner authors interleaving, a member
//! quoting their own message, unaddressed chatter, and words that merely
//! contain the owner's name. Each opens no exchange, and past the owner's
//! answer in an open one, joins nothing and leaves its quiet alone.
//!
//! These prove what the cutter selects from the target ids it is given, not
//! that a live adapter supplies them (§AR-testing.10).

mod fixture;

use akoe_model::{AttentionMode, Seal, SealReason};
use akoe_units::{Placement, Sealed};
use fixture::{BO, CY, Fx, Msg, OWNER, n, t};

fn addressed() -> Fx {
    Fx::room(AttentionMode::Addressed)
}

/// Asserts `msg` opens no exchange in a quiet room, and that the room then
/// holds no unit at all.
fn selects_nothing(fx: &mut Fx, msg: Msg) {
    let (id, cut) = fx.put(msg);
    assert_eq!(cut.placement, Placement::Outside);
    assert!(cut.opened.is_none() && cut.joins.is_empty());
    assert_eq!(fx.unit_of(&id), None);
    assert!(fx.stream.units().is_empty());
}

#[test]
fn a_mention_of_another_member_selects_nothing() {
    // §FS-names.1.6: a mention of another member addresses nothing.
    let mut fx = addressed();
    let msg = fx.m(BO, "12-01 10:00").mention(CY);
    selects_nothing(&mut fx, msg);
}

#[test]
fn a_reply_to_a_non_owners_message_selects_nothing() {
    // §FS-names.1.6: only a native reply to one of the owner's messages addresses the owner.
    let mut fx = addressed();
    let (cy, _) = fx.put(fx.m(CY, "12-01 10:00"));
    let msg = fx.m(BO, "12-01 10:01").reply(&cy, CY);
    selects_nothing(&mut fx, msg);
}

#[test]
fn two_non_owner_authors_interleaving_select_nothing() {
    // §FS-names.1.6: Bo and Cy talking to each other address nothing of the owner's.
    let mut fx = addressed();
    let (first, _) = fx.put(fx.m(BO, "12-01 10:00"));
    let (mut last, mut last_author) = (first, BO);
    for (i, who) in [CY, BO, CY, BO, CY].into_iter().enumerate() {
        let at = format!("12-01 10:{:02}", i + 1);
        let msg = fx
            .m(who, &at)
            .reply(&last, last_author)
            .mention(last_author);
        let id = msg.id();
        selects_nothing(&mut fx, msg);
        (last, last_author) = (id, who);
    }
}

#[test]
fn a_member_quoting_their_own_message_selects_nothing() {
    // §FS-names.1.6: a self-quote quotes no message of the owner's.
    let mut fx = addressed();
    let (own, _) = fx.put(fx.m(BO, "12-01 10:00"));
    let msg = fx.m(BO, "12-01 10:05").reply(&own, BO);
    selects_nothing(&mut fx, msg);
}

#[test]
fn unaddressed_chatter_selects_nothing() {
    // §FS-names.1.6: room traffic with no exchange open joins no unit.
    let mut fx = addressed();
    for (who, at) in [
        (BO, "12-01 10:00"),
        (CY, "12-01 10:01"),
        (BO, "12-01 18:00"),
    ] {
        let msg = fx.m(who, at);
        selects_nothing(&mut fx, msg);
    }
}

#[test]
fn words_that_merely_contain_the_owners_name_select_nothing() {
    // §FS-names.1.6: words that merely contain the owner's name address nothing.
    let mut fx = addressed();
    let msg = fx
        .m(BO, "12-01 10:00")
        .words("@+15550100 Owner, the projector?");
    selects_nothing(&mut fx, msg);
}

#[test]
fn none_of_them_joins_an_answered_exchange_or_restarts_its_quiet() {
    // §FS-names.1.6: past the owner's latest answer only native addressing brings a message in.
    let mut fx = addressed();
    let (bo, _) = fx.put(fx.m(BO, "12-01 10:02").mention(OWNER));
    let (answer, _) = fx.put(fx.m(OWNER, "12-01 10:20").reply(&bo, BO));
    let (cy, _) = fx.put(fx.m(CY, "12-01 11:00"));
    let others = [
        fx.m(BO, "12-01 12:00").mention(CY),
        fx.m(BO, "12-01 13:00").reply(&cy, CY),
        fx.m(CY, "12-01 14:00").reply(&cy, CY),
        fx.m(BO, "12-01 15:00").words("owner?"),
    ];
    for msg in others {
        assert_eq!(fx.put(msg).1.placement, Placement::Waiting(n(1)));
    }
    let seal = Seal {
        at: t("12-01 22:20"),
        reason: SealReason::Closed,
    };
    assert_eq!(fx.check("12-01 22:20"), Some(Sealed { unit: n(1), seal }));
    assert_eq!(fx.members(1), [bo, answer]);
}
