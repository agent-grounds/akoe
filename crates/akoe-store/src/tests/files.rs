//! A store as a file: the quota checked before a commit that grows the record,
//! a backup taken while open, a restore that holds until released, and a
//! cache whose deletion changes no answer (§AR-store.4, §AR-store.5).

use akoe_model::message::Reaction;
use akoe_model::{Network, Outcome};

use super::common::{advance, at, kept, mail_thread, msg, observe, p, reply, said, store, stream};
use crate::{Store, StoreError, quota_reached};

#[test]
fn a_commit_that_would_pass_the_quota_is_not_made() {
    // §AR-store.5's example: the commit is not made; the ledger's Record is exempt.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, _) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    let n = tx
        .admit(&reply(key, 0, "ok", "2026-12-01T09:00:00Z"))
        .unwrap();
    tx.mark_attempting(n, at("2026-12-01T09:00:01Z")).unwrap();
    tx.commit().unwrap();
    let full = s.record_bytes().unwrap();
    assert!(quota_reached(full, full) && !quota_reached(full - 1, full));
    // §AR-store.5.1: a commit that leaves the file at the quota exactly is made.
    let tx = s.begin().unwrap();
    tx.commit_within(Some(full)).unwrap();
    assert_eq!(s.record_bytes().unwrap(), full);

    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-12-01T08:00:00Z");
    let words = "x".repeat(64 * 1024);
    let m = said("m1", "+15550142", "2026-12-01T10:00:00Z", &words);
    observe(&tx, chat, None, &kept(&m)).unwrap();
    let e = tx.commit_within(Some(full)).err().unwrap();
    assert!(matches!(e, StoreError::QuotaFull { .. }));
    let tx = s.read().unwrap();
    assert!(
        tx.find_venue(&crate::ConversationVenue::Stream(p(
            "15550142@s.whatsapp.net"
        )))
        .unwrap()
        .is_none()
    );
    drop(tx);

    let tx = s.begin().unwrap();
    tx.record_outcome(
        n,
        Outcome::Accepted,
        None,
        None,
        at("2026-12-01T10:00:00Z"),
        advance(&tx, key),
    )
    .unwrap();
    tx.commit().unwrap();
    let tx = s.begin().unwrap();
    tx.raise_trouble(crate::TroubleKind::QuotaFull, at("2026-12-01T10:00:00Z"))
        .unwrap();
    tx.commit_within(None).unwrap();
}

#[test]
fn a_restored_store_holds_until_a_person_releases_it() {
    // §AR-store.5: the restore is marked with the time and the copy's date.
    let (dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, _) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    tx.commit().unwrap();
    let copy = dir
        .path()
        .join("backup")
        .join("mail-me")
        .join("store.sqlite");
    s.backup_to(&copy, at("2026-12-02T03:00:00Z")).unwrap();
    assert!(s.read().unwrap().account().unwrap().copied_at.is_none());
    let tx = s.begin().unwrap();
    let n = tx
        .admit(&reply(key, 0, "after the copy", "2026-12-02T09:00:00Z"))
        .unwrap();
    tx.commit().unwrap();
    let uuid = s.read().unwrap().account().unwrap().uuid;
    let path = s.path().to_owned();
    drop(s);

    let mut s = Store::restore(&copy, &path, at("2026-12-03T08:00:00Z")).unwrap();
    let tx = s.begin().unwrap();
    let acct = tx.account().unwrap();
    assert_eq!(acct.uuid, uuid);
    let hold = tx.restore_hold().unwrap().unwrap();
    assert_eq!(hold.restored_at, at("2026-12-03T08:00:00Z"));
    assert_eq!(hold.copy.to_string(), "2026-12-02");
    assert_eq!(tx.restored_copy().unwrap(), Some(hold.copy));
    assert!(
        tx.operation(n).unwrap().is_none(),
        "admitted after the copy"
    );
    assert_eq!(
        tx.attention(at("2026-12-03T09:00:00Z")).unwrap().restore,
        Some(hold)
    );
    assert!(tx.release_restore(at("2026-12-03T10:00:00Z")).unwrap());
    assert!(!tx.release_restore(at("2026-12-03T10:00:01Z")).unwrap());
    assert!(tx.restore_hold().unwrap().is_none());
    let a = tx.attention(at("2026-12-03T11:00:00Z")).unwrap();
    assert_eq!(
        (a.restore, a.changed_at),
        (None, Some(at("2026-12-03T10:00:00Z")))
    );
}

#[test]
fn deleting_the_cache_changes_no_answer_but_the_cost() {
    // §AR-store.4: the cache tables go; units, memberships and generations stay.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "C024BE91L", "2026-12-01T08:00:00Z");
    let m = msg("1733.0001", "U0ANA", "2026-12-01T08:00:00Z");
    let rec = observe(&tx, chat, None, &super::common::inbound(&m)).unwrap();
    let files = akoe_model::message::Attachments::default();
    tx.put_chat_cache(rec.id, Some("standup moved"), &files)
        .unwrap();
    let r = Reaction {
        author: p("U0BO"),
        on: p("1733.0001"),
        emoji: "eyes".into(),
        added: true,
        at: at("2026-12-01T08:01:00Z"),
    };
    assert!(tx.record_reaction(chat, &r, false).unwrap());
    let before = tx.messages_of(chat).unwrap();
    assert_eq!(before[0].words.as_deref(), Some("standup moved"));
    assert_eq!(before[0].reactions.len(), 1);
    tx.clear_cache(Network::Slack).unwrap();
    let after = tx.messages_of(chat).unwrap();
    assert_eq!(
        (after[0].words.as_deref(), after[0].reactions.len()),
        (None, 0)
    );
    assert_eq!(
        (after[0].id, after[0].generation),
        (before[0].id, before[0].generation)
    );
    // On a keeper reactions are record and stay.
    let wa = stream(&tx, "15550142@s.whatsapp.net", "2026-12-01T08:00:00Z");
    let m = msg("3EB0A2", "+15550142", "2026-12-01T08:00:00Z");
    observe(&tx, wa, None, &super::common::inbound(&m)).unwrap();
    let r = Reaction {
        on: p("3EB0A2"),
        author: p("+15550100"),
        ..r
    };
    tx.record_reaction(wa, &r, true).unwrap();
    tx.clear_cache(Network::WhatsApp).unwrap();
    let kept = tx.messages_of(wa).unwrap();
    assert!(kept[0].reactions[0].mine);
}

#[test]
fn a_restore_whose_copy_cannot_be_read_keeps_the_old_store() {
    // §AR-store.5: nothing of the old store goes before the copy is in hand.
    let (dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, _) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    tx.commit().unwrap();
    let path = s.path().to_owned();
    drop(s);
    let missing = dir
        .path()
        .join("backup")
        .join("mail-me")
        .join("store.sqlite");
    assert!(Store::restore(&missing, &path, at("2026-12-03T08:00:00Z")).is_err());
    let mut s = Store::open(&path).unwrap();
    let tx = s.read().unwrap();
    assert!(
        tx.conversation(key).unwrap().is_some(),
        "the old store stays"
    );
    assert!(tx.restore_hold().unwrap().is_none());
}

#[test]
fn a_restore_whose_copy_is_no_store_keeps_the_old_store() {
    // §AR-store.5.1: a copy that cannot be read as a store, garbage, empty, truncated or
    // newer than this Akoe, stops before anything of the old store is touched.
    let (dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, _) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    tx.commit().unwrap();
    let uuid = s.read().unwrap().account().unwrap().uuid;
    let copies = dir.path().join("backup");
    let newer = copies.join("newer.sqlite");
    s.backup_to(&newer, at("2026-12-02T03:00:00Z")).unwrap();
    rusqlite::Connection::open(&newer)
        .unwrap()
        .pragma_update(None, "user_version", 999)
        .unwrap();
    let truncated = copies.join("truncated.sqlite");
    s.backup_to(&truncated, at("2026-12-02T03:00:00Z")).unwrap();
    let len = std::fs::metadata(&truncated).unwrap().len();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&truncated)
        .unwrap();
    file.set_len(len / 2).unwrap();
    let garbage = copies.join("garbage.sqlite");
    std::fs::write(&garbage, [0x42; 8192]).unwrap();
    let empty = copies.join("empty.sqlite");
    std::fs::write(&empty, b"").unwrap();
    let path = s.path().to_owned();
    drop(s);
    let incoming = path.with_file_name("store.sqlite.restoring");
    for copy in [&garbage, &empty, &truncated, &newer] {
        let before = std::fs::read(&path).unwrap();
        let e = Store::restore(copy, &path, at("2026-12-03T08:00:00Z"));
        assert!(e.is_err(), "{copy:?} was restored");
        assert_eq!(std::fs::read(&path).unwrap(), before, "{copy:?}");
        assert!(!incoming.exists(), "{copy:?} left its staged copy");
        let mut s = Store::open(&path).unwrap();
        let tx = s.read().unwrap();
        assert_eq!(tx.account().unwrap().uuid, uuid, "{copy:?}");
        assert!(tx.conversation(key).unwrap().is_some(), "{copy:?}");
        assert!(tx.restore_hold().unwrap().is_none(), "{copy:?}");
    }
}

#[test]
fn a_restored_copy_is_held_before_it_replaces_the_store() {
    // §AR-store.5.1: the copy is opened and marked beside the store, so a stop right after
    // the rename still finds the account held, admitting nothing new.
    let (dir, s) = store();
    let copy = dir.path().join("backup").join("store.sqlite");
    s.backup_to(&copy, at("2026-12-02T03:00:00Z")).unwrap();
    let path = s.path().to_owned();
    drop(s);
    let incoming = path.with_file_name("store.sqlite.restoring");
    crate::files::stage(&copy, &incoming, at("2026-12-03T08:00:00Z")).unwrap();
    assert!(
        Store::open(&path)
            .unwrap()
            .read()
            .unwrap()
            .restore_hold()
            .unwrap()
            .is_none()
    );
    // Akoe stops right after the rename.
    std::fs::rename(&incoming, &path).unwrap();
    let mut s = Store::open(&path).unwrap();
    let hold = s.read().unwrap().restore_hold().unwrap().unwrap();
    assert_eq!(hold.restored_at, at("2026-12-03T08:00:00Z"));
    assert_eq!(hold.copy.to_string(), "2026-12-02");
}
