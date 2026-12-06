//! The conversation row's room, a native task's state, and the account row's
//! grant expiry (§AR-store.2).

use akoe_model::message::TaskState;
use akoe_model::{Generation, Room};

use super::common::{at, inbound, mail_thread, msg, observe, p, store};
use crate::{ConversationVenue, NewConversation};

#[test]
fn a_mail_thread_s_label_room_is_set_once() {
    // §AR-store.2: set once, by its first labelled operation; never re-spelled.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, _) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let deals: Room = p("mail:owner@example.org/label/Deals");
    assert!(tx.set_label_room(key, &deals).unwrap());
    assert!(
        !tx.set_label_room(key, &p("mail:owner@example.org/label/Other"))
            .unwrap()
    );
    assert_eq!(
        tx.conversation_known(key).unwrap().room,
        Some(deals.clone())
    );
    assert_eq!(
        tx.rooms_seen().unwrap(),
        [(deals, at("2026-11-01T08:00:00Z"))]
    );
}

#[test]
fn a_thread_whose_parent_is_unknown_is_listed() {
    // §AR-store.2: a native thread with no established room is an unsupported mapping.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let c = tx
        .create_conversation(&NewConversation {
            venue: ConversationVenue::Thread(p("1733.0001")),
            room: None,
            parent_unknown: true,
            first_seen: at("2026-11-01T08:00:00Z"),
        })
        .unwrap();
    assert!(c.unit.is_some(), "a native thread has its one unit");
    assert_eq!(tx.unsupported_threads().unwrap(), [c.key]);
    let rec = tx.conversation_known(c.key).unwrap();
    assert_eq!(rec.reported, p("1733.0001"));
}

#[test]
fn a_task_state_moves_no_generation() {
    // §AR-store.2: observed holds the native task and whether it is open.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let m = msg("a1@example.com", "bo@example.com", "2026-11-01T08:00:00Z");
    observe(&tx, key, Some(unit), &inbound(&m)).unwrap();
    assert!(tx.set_task(key, &m.native_id, TaskState::Open).unwrap());
    assert!(
        !tx.set_task(key, &p("none@example.com"), TaskState::Open)
            .unwrap()
    );
    assert_eq!(tx.generation(key).unwrap(), Generation(1));
    assert_eq!(tx.members(unit).unwrap()[0].task, Some(TaskState::Open));
}

#[test]
fn the_account_keeps_the_grant_s_expiry() {
    // §AR-store.2: the session or grant's expiry, which the pairing warning reads.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    tx.set_grant_expiry(Some(at("2027-01-01T00:00:00Z")))
        .unwrap();
    assert_eq!(
        tx.account().unwrap().grant_expires_at,
        Some(at("2027-01-01T00:00:00Z"))
    );
    tx.set_grant_expiry(None).unwrap();
    assert_eq!(tx.account().unwrap().grant_expires_at, None);
}

#[test]
fn every_row_of_a_merged_mail_thread_reports_its_one_label_room() {
    // §AR-store.2.2: a mail thread's room is written once, on its set's canonical conversation,
    // and every row of the set reports it (§AR-store.2).
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let room = |label: &str| -> Room { p(&format!("mail:owner@example.org/label/{label}")) };
    let rooms = |keys: &[_]| -> Vec<Option<Room>> {
        keys.iter()
            .map(|k| tx.conversation_known(*k).unwrap().room)
            .collect()
    };
    // Labelled through the row that joined, after the merge.
    let (a, _) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let (b, _) = mail_thread(&tx, "2026-11-01T09:00:00Z");
    tx.merge(a, b, at("2026-11-01T10:00:00Z")).unwrap();
    assert!(tx.set_label_room(b, &room("Billing")).unwrap());
    assert_eq!(
        rooms(&[a, b]),
        [Some(room("Billing")), Some(room("Billing"))]
    );
    // Labelled before the merge, on the row that joins: the set keeps that room.
    let (c, _) = mail_thread(&tx, "2026-11-02T08:00:00Z");
    let (d, _) = mail_thread(&tx, "2026-11-02T09:00:00Z");
    assert!(tx.set_label_room(d, &room("Orders")).unwrap());
    tx.merge(c, d, at("2026-11-02T10:00:00Z")).unwrap();
    assert!(!tx.set_label_room(c, &room("Other")).unwrap());
    assert_eq!(rooms(&[c, d]), [Some(room("Orders")), Some(room("Orders"))]);
    // Both labelled before the merge: the canonical's stays.
    let (e, _) = mail_thread(&tx, "2026-11-03T08:00:00Z");
    let (f, _) = mail_thread(&tx, "2026-11-03T09:00:00Z");
    assert!(tx.set_label_room(e, &room("Deals")).unwrap());
    assert!(tx.set_label_room(f, &room("Leads")).unwrap());
    tx.merge(e, f, at("2026-11-03T10:00:00Z")).unwrap();
    assert_eq!(rooms(&[e, f]), [Some(room("Deals")), Some(room("Deals"))]);
    let seen: Vec<Room> = tx.rooms_seen().unwrap().into_iter().map(|r| r.0).collect();
    assert_eq!(seen, [room("Billing"), room("Deals"), room("Orders")]);
}

#[test]
fn the_threads_in_a_label_room_are_listed_once_each_with_their_sets_ids() {
    // §AR-store.4.1: a split reader is given each labelled set's label and every id it holds.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let room = |label: &str| -> Room { p(&format!("mail:owner@example.org/label/{label}")) };
    let (a, ua) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let (b, _) = mail_thread(&tx, "2026-11-01T09:00:00Z");
    let (direct, _) = mail_thread(&tx, "2026-11-01T10:00:00Z");
    tx.add_alias(&p("<s1@example.org>"), a, at("2026-11-01T08:00:00Z"))
        .unwrap();
    let quote = msg("<q1@example.com>", "bo@example.com", "2026-11-01T08:30:00Z");
    observe(&tx, a, Some(ua), &inbound(&quote)).unwrap();
    tx.add_alias(&p("<s2@example.org>"), b, at("2026-11-01T09:00:00Z"))
        .unwrap();
    tx.add_alias(&p("<d1@example.com>"), direct, at("2026-11-01T10:00:00Z"))
        .unwrap();
    assert!(tx.set_label_room(b, &room("Leads")).unwrap());
    assert!(tx.set_label_room(a, &room("Deals")).unwrap());
    tx.merge(a, b, at("2026-11-02T08:00:00Z")).unwrap();
    let listed = tx.labelled_threads().unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].conversation, a);
    assert_eq!(listed[0].label, "Deals");
    let ids: Vec<&str> = listed[0].message_ids.iter().map(|i| i.as_str()).collect();
    assert_eq!(
        ids,
        ["<q1@example.com>", "<s1@example.org>", "<s2@example.org>"]
    );
}
