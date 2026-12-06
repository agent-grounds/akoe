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
