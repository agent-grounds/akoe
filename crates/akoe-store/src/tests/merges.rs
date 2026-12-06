//! Merges and aliases: one set whose canonical conversation is the oldest,
//! one generation past the greater of the two, a lookup across both keys, and
//! units that report the members of both (§AR-store.2).

use akoe_model::diagnosis::StaleCause;
use akoe_model::{ConversationId, Generation, PersonId};

use super::common::{at, inbound, mail_thread, msg, observe, p, reply, store};
use crate::{AliasOutcome, ConversationVenue};

#[test]
fn a_merge_joins_two_threads_into_one_set() {
    // §AR-store.2: the canonical is the lowest key; the set moves past the greater.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (a, ua) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let (b, ub) = mail_thread(&tx, "2026-11-02T08:00:00Z");
    for n in 1..=2 {
        let m = msg(
            &format!("a{n}@example.com"),
            "bo@example.com",
            "2026-11-01T08:00:00Z",
        );
        observe(&tx, a, Some(ua), &inbound(&m)).unwrap();
    }
    let m = msg("b1@example.com", "bo@example.com", "2026-11-02T08:00:00Z");
    observe(&tx, b, Some(ub), &inbound(&m)).unwrap();
    // A send saved through b's descriptor, before anyone knew.
    let op = tx
        .admit(&reply(b, 1, "Noted", "2026-11-02T09:00:00Z"))
        .unwrap();

    let merged = tx.merge(b, a, at("2026-11-03T08:00:00Z")).unwrap();
    assert_eq!(
        (merged.canonical, merged.generation, merged.new),
        (a, Generation(3), true)
    );
    let again = tx.merge(a, b, at("2026-11-03T09:00:00Z")).unwrap();
    assert!(!again.new, "a merge is recorded once");
    assert_eq!(tx.generation(b).unwrap(), Generation(3));
    assert_eq!(tx.canonical(b).unwrap(), a);
    assert_eq!(tx.set_members(b).unwrap(), [a, b]);
    let rows = tx.merges_of(a).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].other, b);
    assert_eq!(rows[0].other_id, p::<ConversationId>("k2"));
    assert_eq!(rows[0].generation, Generation(3));

    // The Blocked step reads every operation of the set. The lookup does not: before the
    // merge each key counted on its own, so b's operation at generation 1 is no draft of
    // a's; the ledger counts it for a only from the generation merges_of gives
    // (§AR-ledger.2.1).
    let set = tx.operations_of(a).unwrap();
    assert_eq!(set.iter().map(|o| o.number).collect::<Vec<_>>(), [op]);
    assert_eq!(set[0].conversation, b);
    assert_eq!(tx.blocker(a).unwrap().unwrap().operation, op);

    // The Stale step names the merge, by the other issued id.
    let stale = tx.stale_fact(a, Generation(2)).unwrap().unwrap();
    assert_eq!(stale.generation, Generation(3));
    assert_eq!(
        stale.cause,
        StaleCause::Merge {
            other: p("k2"),
            found_at: at("2026-11-03T08:00:00Z")
        }
    );

    // A later message goes to the canonical and both units report it.
    let late = msg("a3@example.com", "bo@example.com", "2026-11-04T08:00:00Z");
    let rec = observe(&tx, b, Some(ub), &inbound(&late)).unwrap();
    assert_eq!(rec.generation, Some(Generation(4)));
    assert_eq!(tx.message_unit(rec.id).unwrap(), Some(ua));
    let both: Vec<_> = tx
        .members(ub)
        .unwrap()
        .into_iter()
        .map(|m| m.native_id)
        .collect();
    assert_eq!(both.len(), 4);
    assert_eq!(tx.members(ua).unwrap().len(), 4);
    let units = tx.units_of(b).unwrap();
    assert_eq!((units[0].members, units[0].generation), (4, Generation(4)));
}

#[test]
fn an_inbound_message_after_a_merge_brings_back_either_retired_row() {
    // §AR-store.2: an inbound message brings back either unit a person retired.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (a, ua) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let (b, ub) = mail_thread(&tx, "2026-11-02T08:00:00Z");
    let m = msg("a1@example.com", "bo@example.com", "2026-11-01T08:00:00Z");
    observe(&tx, a, Some(ua), &inbound(&m)).unwrap();
    let m = msg("b1@example.com", "bo@example.com", "2026-11-02T08:00:00Z");
    observe(&tx, b, Some(ub), &inbound(&m)).unwrap();
    tx.retire_unit(ub, 1000, at("2026-11-02T10:00:00Z"))
        .unwrap();
    tx.merge(a, b, at("2026-11-03T08:00:00Z")).unwrap();
    assert!(
        tx.unit_known(ub).unwrap().retired,
        "a merge asks nothing of a person"
    );
    let late = msg("a2@example.com", "cy@example.com", "2026-11-04T08:00:00Z");
    observe(&tx, a, Some(ua), &inbound(&late)).unwrap();
    assert!(!tx.unit_known(ub).unwrap().retired);
}

#[test]
fn an_alias_names_one_conversation_and_finds_it_again() {
    // §AR-store.2: a native form and the conversation it belongs to.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (a, ua) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let (b, _) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let t = at("2026-11-01T08:00:00Z");
    let gmail = p("thread-18c2f0a1");
    assert_eq!(tx.add_alias(&gmail, a, t).unwrap(), AliasOutcome::Added);
    assert_eq!(tx.add_alias(&gmail, a, t).unwrap(), AliasOutcome::Known);
    assert_eq!(tx.add_alias(&gmail, b, t).unwrap(), AliasOutcome::Other(a));
    assert_eq!(tx.conversation_of(&gmail).unwrap(), Some(a));
    let m = msg("a1@example.com", "bo@example.com", "2026-11-01T08:00:00Z");
    observe(&tx, a, Some(ua), &inbound(&m)).unwrap();
    assert_eq!(tx.conversation_of(&p("a1@example.com")).unwrap(), Some(a));
    assert_eq!(tx.conversation_of(&p("none@example.com")).unwrap(), None);
    assert_eq!(tx.aliases(a).unwrap(), [gmail]);
    tx.merge(a, b, t).unwrap();
    assert_eq!(
        tx.add_alias(&p("thread-18c2f0a1"), b, t).unwrap(),
        AliasOutcome::Known
    );
}

#[test]
fn a_person_keeps_the_form_first_reported() {
    // §AR-store.2: person_alias maps every native form to the first one.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let t = at("2026-11-01T08:00:00Z");
    let phone: PersonId = p("+15550142");
    let lid: PersonId = p("8812345@lid");
    assert_eq!(tx.add_person_alias(&phone, &phone, t).unwrap(), phone);
    assert_eq!(tx.add_person_alias(&phone, &lid, t).unwrap(), phone);
    assert_eq!(tx.person_form(&lid).unwrap(), Some(phone.clone()));
    assert_eq!(tx.person_aliases(&phone).unwrap(), [lid]);
    assert_eq!(tx.person_form(&p("+15550199")).unwrap(), None);
}

#[test]
fn a_venue_is_found_by_its_native_id() {
    // §AR-store.2: one conversation per native thread or stream.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let venue = ConversationVenue::Stream(p("C024BE91L"));
    let key = super::common::stream(&tx, "C024BE91L", "2026-11-01T08:00:00Z");
    assert_eq!(tx.find_venue(&venue).unwrap(), Some(key));
    assert_eq!(
        tx.find_venue(&ConversationVenue::Stream(p("C9"))).unwrap(),
        None
    );
    assert!(
        tx.units_of(key).unwrap().is_empty(),
        "a stream opens no unit itself"
    );
}
