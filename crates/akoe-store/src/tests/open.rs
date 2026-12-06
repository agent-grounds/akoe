//! The file and the account row: WAL and full sync, the schema version, a
//! newer store refused, the UUID kept, and an identity reset that moves
//! reported ids and keeps every key (§AR-store.1, §AR-store.2).

use akoe_model::{ConversationId, IdentityEpoch, PersonId, Room};

use super::common::{at, mail_thread, p, store};
use crate::{ConversationVenue, IdentityCheck, NewConversation, Store, StoreError};

#[test]
fn a_store_is_one_wal_file_with_full_sync() {
    // §AR-store.1: WAL mode with synchronous = FULL, the version in user_version.
    let (dir, mut s) = store();
    assert!(s.path().ends_with("mail-me/store.sqlite"));
    let tx = s.read().unwrap();
    let mode: String = tx
        .conn()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    let sync: i64 = tx
        .conn()
        .query_row("PRAGMA synchronous", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sync, 2, "FULL");
    let version: i64 = tx
        .conn()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, i64::from(crate::SCHEMA_VERSION));
    drop(tx);
    drop(dir);
}

#[test]
fn reopening_keeps_the_uuid_and_a_newer_store_is_refused() {
    // §AR-store.1: akoed refuses a store newer than itself; §FS-names.4.1 keeps the UUID.
    let (dir, mut s) = store();
    let path = s.path().to_owned();
    let uuid = s.read().unwrap().account().unwrap().uuid;
    drop(s);
    let mut again = Store::open(&path).unwrap();
    assert_eq!(again.read().unwrap().account().unwrap().uuid, uuid);
    again
        .conn()
        .pragma_update(None, "user_version", crate::SCHEMA_VERSION + 1)
        .unwrap();
    drop(again);
    let e = Store::open(&path).err().unwrap();
    assert!(matches!(e, StoreError::TooNew { .. }));
    let newer = crate::SCHEMA_VERSION + 1;
    assert_eq!(
        e.to_string(),
        format!("store version {newer} is newer than this akoe")
    );
    drop(dir);
}

#[test]
fn a_room_keeps_its_first_spelling_across_a_reopen() {
    // §AR-store.1: no reopen or migration re-spells a stored room.
    let (dir, mut s) = store();
    let room: Room = p("discord:7/42");
    let tx = s.begin().unwrap();
    tx.create_conversation(&NewConversation {
        venue: ConversationVenue::Stream(p("42")),
        room: Some(room.clone()),
        parent_unknown: false,
        first_seen: at("2026-11-05T09:00:00Z"),
    })
    .unwrap();
    tx.commit().unwrap();
    let path = s.path().to_owned();
    drop(s);
    let mut s = Store::open(&path).unwrap();
    let seen = s.read().unwrap().rooms_seen().unwrap();
    assert_eq!(seen, [(room, at("2026-11-05T09:00:00Z"))]);
    assert_eq!(seen[0].0.to_string(), "discord:7/42");
    drop(dir);
}

#[test]
fn an_identity_reset_moves_reported_ids_and_keeps_keys() {
    // §AR-store.2's example: conversation 17 is k17 in epoch 1 and k17b after a reset.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let mut key = mail_thread(&tx, "2026-10-01T08:00:00Z").0;
    for _ in 1..17 {
        key = mail_thread(&tx, "2026-10-01T08:00:00Z").0;
    }
    assert_eq!(key.0, 17);
    let before = tx.conversation_known(key).unwrap().reported;
    assert_eq!(before, p::<ConversationId>("k17"));
    assert_eq!(tx.reset_identity().unwrap(), IdentityEpoch::FIRST.next());
    let after = tx.conversation_known(key).unwrap();
    assert_eq!(after.reported, p::<ConversationId>("k17b"));
    assert_eq!(after.key, key);
    // The old id is no longer reported; the new one resolves to the same key.
    assert!(tx.resolve_reported(&before).unwrap().is_none());
    let r = tx.resolve_reported(&after.reported).unwrap().unwrap();
    assert_eq!(r.conversation, key);
}

#[test]
fn a_different_identity_is_a_new_namespace() {
    // §FS-names.4.1: pairing another identity must not reuse the account's history.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let me: PersonId = p("+15550100");
    assert_eq!(tx.verify_identity(&me).unwrap(), IdentityCheck::First);
    assert_eq!(tx.verify_identity(&me).unwrap(), IdentityCheck::Same);
    let other: PersonId = p("+15550177");
    assert_eq!(
        tx.verify_identity(&other).unwrap(),
        IdentityCheck::Different
    );
    assert_eq!(tx.account().unwrap().identity, Some(me));
}

#[test]
fn a_cursor_moves_with_what_it_covers() {
    // §AR-store.2: a keeper's committed frontier; §FS-record.2.1: one transaction.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    tx.set_cursor("sync", "s1", at("2026-12-01T08:00:00Z"))
        .unwrap();
    drop(tx);
    assert_eq!(s.read().unwrap().cursor("sync").unwrap(), None);
    let tx = s.begin().unwrap();
    tx.set_cursor("sync", "s2", at("2026-12-01T08:00:00Z"))
        .unwrap();
    tx.commit().unwrap();
    assert_eq!(
        s.read().unwrap().cursor("sync").unwrap().as_deref(),
        Some("s2")
    );
}
