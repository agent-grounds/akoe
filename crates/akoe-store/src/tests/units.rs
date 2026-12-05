//! Units, memberships and retirement: one unsealed unit per stream, ordinals
//! that continue, a membership written once, and a retired unit brought back
//! by an inbound change in it alone (§AR-store.2.1).

use akoe_model::message::{Revision, Tombstone};
use akoe_model::unit::{Seal, SealReason};
use akoe_model::{ConversationId, Generation, UnitKind};

use super::common::{at, inbound, kept, msg, own, p, said, store, stream};
use crate::{NewUnit, StoreError, UnitId};

fn episode(when: &str, title: &str) -> NewUnit {
    NewUnit {
        kind: UnitKind::Episode,
        opened_at: at(when),
        scope: None,
        mode: None,
        title: Some(title.to_owned()),
        title_from: None,
    }
}

#[test]
fn ana_s_chat_seals_one_episode_and_opens_the_next() {
    // §AR-store.2.1's example: in one transaction seal ~3 closed, open ~4, record her message.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-11-01T08:00:00Z");
    let mut last = UnitId(0);
    for n in 1..=3 {
        let u = tx
            .open_unit(chat, &episode("2026-11-01T08:00:00Z", "Ana: hi"))
            .unwrap();
        let m = said(&format!("m{n}"), "+15550142", "2026-11-01T08:00:00Z", "hi");
        tx.record_message(chat, Some(u), &kept(&m)).unwrap();
        if n < 3 {
            let seal = Seal {
                at: at("2026-11-02T08:00:00Z"),
                reason: SealReason::Closed,
            };
            tx.seal_unit(u, seal).unwrap();
        }
        last = u;
    }
    let answer = said("m4", "+15550100", "2026-11-03T21:00:00Z", "See you Friday");
    tx.record_message(chat, Some(last), &own(&answer)).unwrap();
    tx.commit().unwrap();

    let tx = s.begin().unwrap();
    let closed = Seal {
        at: at("2026-11-04T09:30:00Z"),
        reason: SealReason::Closed,
    };
    tx.seal_unit(last, closed).unwrap();
    let u4 = tx
        .open_unit(
            chat,
            &episode("2026-11-04T09:30:00Z", "Ana: Lunch on Friday?"),
        )
        .unwrap();
    let lunch = said(
        "m5",
        "+15550142",
        "2026-11-04T09:30:00Z",
        "Lunch on Friday?",
    );
    let rec = tx.record_message(chat, Some(u4), &kept(&lunch)).unwrap();
    tx.commit().unwrap();
    assert_eq!(rec.generation, Some(Generation(5)));

    let tx = s.read().unwrap();
    let units = tx.units_of(chat).unwrap();
    assert_eq!(units.len(), 4);
    let (u3, u4) = (&units[2], &units[3]);
    assert_eq!(
        u3.reported,
        p::<ConversationId>("15550142@s.whatsapp.net~3")
    );
    assert_eq!(u3.seal.unwrap().reason, SealReason::Closed);
    assert!(!u3.newest && u4.newest);
    assert_eq!(u4.title.as_deref(), Some("Ana: Lunch on Friday?"));
    assert_eq!(u4.updated_at, Some(at("2026-11-04T09:30:00Z")));
    let members = tx.members(u4.id).unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].words.as_deref(), Some("Lunch on Friday?"));
    let resolved = tx.resolve_reported(&u3.reported).unwrap().unwrap();
    assert_eq!((resolved.conversation, resolved.unit), (chat, Some(u3.id)));
    let whole = tx
        .resolve_reported(&p("15550142@s.whatsapp.net"))
        .unwrap()
        .unwrap();
    assert_eq!((whole.conversation, whole.unit), (chat, None));
}

#[test]
fn a_stream_has_one_unsealed_unit_and_a_sealed_one_takes_no_member() {
    // §AR-store.2.1: a partial unique index; a sealed unit takes no new member.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "G@g.us", "2026-11-01T08:00:00Z");
    let u1 = tx
        .open_unit(chat, &episode("2026-11-01T08:00:00Z", "G: a"))
        .unwrap();
    let again = tx.open_unit(chat, &episode("2026-11-01T08:00:00Z", "G: b"));
    assert!(matches!(again, Err(StoreError::Conflict(_))));
    let seal = Seal {
        at: at("2026-11-02T08:00:00Z"),
        reason: SealReason::Mode,
    };
    tx.seal_unit(u1, seal).unwrap();
    assert!(tx.seal_unit(u1, seal).is_err(), "a seal is once");
    let late = msg("late", "+15550152", "2026-11-02T09:00:00Z");
    assert!(tx.record_message(chat, Some(u1), &inbound(&late)).is_err());
    let u2 = tx
        .open_unit(chat, &episode("2026-11-02T09:00:00Z", "G: c"))
        .unwrap();
    assert_eq!(tx.unit_known(u2).unwrap().ordinal.get(), 2);
}

#[test]
fn a_membership_is_written_once_and_left_out_traffic_still_advances() {
    // §AR-store.2.1: membership once, never changed; a message no unit holds keeps its row.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let room = stream(&tx, "G@g.us", "2026-11-01T08:00:00Z");
    let mut ex = episode("2026-11-01T10:02:00Z", "G: projector");
    ex.kind = UnitKind::Exchange;
    let u = tx.open_unit(room, &ex).unwrap();
    let bo = msg("bo", "+15550152", "2026-11-01T10:02:00Z");
    tx.record_message(room, Some(u), &inbound(&bo)).unwrap();
    let cy = msg("cy", "+15550153", "2026-11-01T10:03:00Z");
    let cy = tx.record_message(room, None, &inbound(&cy)).unwrap();
    assert_eq!(cy.generation, Some(Generation(2)));
    let football = msg("fb", "+15550153", "2026-11-01T10:25:00Z");
    let fb = tx.record_message(room, None, &inbound(&football)).unwrap();
    assert_eq!(
        fb.generation,
        Some(Generation(3)),
        "left-out traffic advances"
    );
    // The owner's answer brings Cy in; the membership is then fixed.
    tx.join_unit(cy.id, u).unwrap();
    tx.join_unit(cy.id, u).unwrap();
    let other = tx.open_unit(room, &ex);
    assert!(other.is_err(), "still one open exchange");
    assert_eq!(tx.members(u).unwrap().len(), 2);
    assert_eq!(tx.messages_of(room).unwrap().len(), 3);
    assert!(tx.message_unit(fb.id).unwrap().is_none());
    let seal = Seal {
        at: at("2026-11-01T22:20:00Z"),
        reason: SealReason::Closed,
    };
    tx.seal_unit(u, seal).unwrap();
    assert!(
        tx.join_unit(fb.id, u).is_err(),
        "a sealed exchange takes no member"
    );
}

#[test]
fn a_retired_unit_comes_back_on_an_inbound_change_in_it_alone() {
    // §AR-store.2.1's example: ~3 retired at 40, Ana's edit at 41 brings it back.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-11-01T08:00:00Z");
    let u3 = tx
        .open_unit(chat, &episode("2026-11-01T08:00:00Z", "Ana: €100"))
        .unwrap();
    let offer = said("m1", "+15550142", "2026-11-01T08:00:00Z", "€100");
    tx.record_message(chat, Some(u3), &kept(&offer)).unwrap();
    let mine = said("m2", "+15550100", "2026-11-01T09:00:00Z", "ok");
    tx.record_message(chat, Some(u3), &own(&mine)).unwrap();
    let seal = Seal {
        at: at("2026-11-02T09:00:00Z"),
        reason: SealReason::Closed,
    };
    tx.seal_unit(u3, seal).unwrap();
    let u4 = tx
        .open_unit(chat, &episode("2026-11-03T08:00:00Z", "Ana: x"))
        .unwrap();
    let next = said("m3", "+15550142", "2026-11-03T08:00:00Z", "x");
    tx.record_message(chat, Some(u4), &kept(&next)).unwrap();
    let r = tx
        .retire_unit(u3, 1001, at("2026-11-20T08:00:00Z"))
        .unwrap();
    assert_eq!(r.generation, Generation(3));
    assert!(tx.unit_known(u3).unwrap().retired);

    // Traffic in another unit, and the owner's own edit, leave it retired.
    let more = said("m4", "+15550142", "2026-11-21T08:00:00Z", "y");
    tx.record_message(chat, Some(u4), &kept(&more)).unwrap();
    let mine_edit = Revision {
        message: p("m2"),
        words: Some("okay".into()),
        at: at("2026-11-21T09:00:00Z"),
    };
    tx.record_revision(chat, &mine_edit, true).unwrap().unwrap();
    assert!(tx.unit_known(u3).unwrap().retired);
    let reported: Vec<UnitId> = tx.reported_units().unwrap().iter().map(|u| u.id).collect();
    assert_eq!(reported, [u4]);

    // Ana's edit of her own message in ~3 brings it back, with its members.
    let edit = Revision {
        message: p("m1"),
        words: Some("€1,000".into()),
        at: at("2026-11-22T08:00:00Z"),
    };
    let e = tx.record_revision(chat, &edit, true).unwrap().unwrap();
    assert_eq!((e.revision, e.unit), (2, Some(u3)));
    let back = tx.unit_known(u3).unwrap();
    assert!(!back.retired && back.retirement.is_some());
    assert_eq!(back.updated_at, Some(at("2026-11-22T08:00:00Z")));
    let members = tx.members(u3).unwrap();
    assert_eq!(members[0].words.as_deref(), Some("€1,000"));
    assert_eq!(
        (members[0].revision, members[0].sent_at),
        (2, at("2026-11-01T08:00:00Z"))
    );
    assert!(
        tx.record_revision(chat, &edit, true).unwrap().is_none(),
        "an edit counts once"
    );

    // A deletion shows no words.
    let gone = Tombstone {
        message: p("m3"),
        at: at("2026-11-23T08:00:00Z"),
        deletion_text: None,
    };
    tx.record_tombstone(chat, &gone).unwrap().unwrap();
    let m3 = tx.members(u4).unwrap().remove(0);
    assert!(m3.words.is_none() && m3.tombstone.is_some());
}

#[test]
fn a_title_follows_the_message_it_was_taken_from() {
    // §AR-store.2.1: the title is rewritten only when its message is revised.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-11-01T08:00:00Z");
    let m = said("m1", "+15550142", "2026-11-01T08:00:00Z", "Lunch?");
    let rec = tx.record_message(chat, None, &kept(&m)).unwrap();
    let mut first = episode("2026-11-01T08:00:00Z", "Ana: Lunch?");
    first.title_from = Some(rec.id);
    let u = tx.open_unit(chat, &first).unwrap();
    tx.join_unit(rec.id, u).unwrap();
    assert_eq!(tx.units_titled_from(rec.id).unwrap(), [u]);
    tx.set_title(u, Some("Ana: Lunch on Friday?")).unwrap();
    let unit = tx.unit_known(u).unwrap();
    assert_eq!(unit.title.as_deref(), Some("Ana: Lunch on Friday?"));
    assert_eq!(unit.title_from, Some(rec.id));
}
