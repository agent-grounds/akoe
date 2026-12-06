//! The reads the forge and the mail reader make: the mail index and the
//! people written to, what moved after a cursor, and the threads the record
//! keeps selected (§AR-store.4, §AR-store.2).

use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};
use akoe_model::message::Reaction;
use akoe_model::scope::ScopeVersion;
use akoe_model::{NativeId, Outcome};

use super::common::{
    advance, at, inbound, kept, mail_thread, msg, observe, own, p, reply, said, store, stream,
};

fn row(folder: &str, uid: u32, id: &str, refs: &[&str], to: &[&str]) -> MailIndexRow {
    MailIndexRow {
        location: MailLocation {
            folder: folder.into(),
            uidvalidity: 7,
            uid,
        },
        headers: MailHeaders {
            message_id: Some(p(id)),
            references: refs.iter().map(|r| p::<NativeId>(r)).collect(),
            in_reply_to: refs.last().map(|r| p::<NativeId>(r)).into_iter().collect(),
            subject: Some("Order 12".into()),
            from: vec!["bo@example.com".into()],
            reply_to: Vec::new(),
            to: to.iter().map(|a| (*a).to_owned()).collect(),
            cc: Vec::new(),
        },
        bcc: Vec::new(),
        date: Some(at("2026-11-01T08:00:00Z")),
        internal_date: at("2026-11-01T08:00:01.123456789Z"),
        size: 2048,
        flags: vec!["\\Seen".into()],
        bulk: false,
        list_post: None,
    }
}

#[test]
fn the_mail_index_finds_a_message_and_what_names_it() {
    // §AR-store.4: a cache row per listed message, with what threading reads.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let first = row("INBOX", 1, "a1@example.com", &[], &["owner@example.org"]);
    let second = row(
        "INBOX",
        2,
        "a2@example.com",
        &["a1@example.com"],
        &["owner@example.org"],
    );
    tx.put_mail_row(&first).unwrap();
    tx.put_mail_row(&second).unwrap();
    tx.put_mail_row(&second).unwrap();
    assert_eq!(
        tx.mail_rows("INBOX", 7).unwrap(),
        [first.clone(), second.clone()]
    );
    assert_eq!(
        tx.mail_rows_of(&p("a2@example.com")).unwrap(),
        std::slice::from_ref(&second)
    );
    assert_eq!(
        tx.mail_rows_naming(&p("a1@example.com")).unwrap(),
        std::slice::from_ref(&second)
    );
    tx.drop_mail_row(&second.location).unwrap();
    assert!(
        tx.mail_rows_naming(&p("a1@example.com"))
            .unwrap()
            .is_empty()
    );
    tx.drop_stale_mail_rows("INBOX", 8).unwrap();
    assert!(tx.mail_rows("INBOX", 7).unwrap().is_empty());
}

#[test]
fn the_people_written_to_come_from_sent_and_accepted_operations() {
    // §AR-store.4: derived, never stored; a failed attempt adds no one.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let mut sent = row("Sent", 1, "s1@example.org", &[], &["Ana@Example.com"]);
    sent.bcc = vec!["cy@example.com".into()];
    tx.put_mail_row(&sent).unwrap();
    tx.put_mail_row(&row(
        "INBOX",
        1,
        "i1@example.com",
        &[],
        &["dan@example.com"],
    ))
    .unwrap();
    let (key, _) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let ok = tx
        .admit(&reply(key, 0, "a", "2026-11-01T09:00:00Z"))
        .unwrap();
    tx.freeze(ok, b"To: Bo <bo@example.com>\r\n\r\na", None)
        .unwrap();
    tx.mark_attempting(ok, at("2026-11-01T09:00:01Z")).unwrap();
    tx.record_outcome(
        ok,
        Outcome::Accepted,
        None,
        None,
        at("2026-11-01T09:00:02Z"),
        advance(&tx, key),
    )
    .unwrap();
    let (other, _) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let failed = tx
        .admit(&reply(other, 0, "b", "2026-11-01T09:00:00Z"))
        .unwrap();
    tx.freeze(failed, b"To: eve@example.com\r\n\r\nb", None)
        .unwrap();
    tx.mark_attempting(failed, at("2026-11-01T09:00:01Z"))
        .unwrap();
    tx.record_outcome(
        failed,
        Outcome::Rejected,
        None,
        None,
        at("2026-11-01T09:00:02Z"),
        None,
    )
    .unwrap();
    let people: Vec<String> = tx.written_to(Some("Sent")).unwrap().into_iter().collect();
    assert_eq!(
        people,
        ["ana@example.com", "bo@example.com", "cy@example.com"]
    );
    assert_eq!(tx.written_to(None).unwrap().len(), 1);
}

#[test]
fn what_moved_after_a_cursor_names_units_and_inbound() {
    // §AR-store.2: every fact carries the observation sequence `wait` compares.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-11-01T08:00:00Z");
    let unit = crate::NewUnit {
        kind: akoe_model::UnitKind::Episode,
        opened_at: at("2026-11-01T08:00:00Z"),
        scope: None,
        mode: None,
        title: None,
        title_from: None,
    };
    let u = tx.open_unit(chat, &unit).unwrap();
    let mine = said("m1", "+15550100", "2026-11-01T08:00:00Z", "Lunch?");
    observe(&tx, chat, Some(u), &own(&mine)).unwrap();
    let cursor = tx.sequence().unwrap();
    assert_eq!(tx.moved_since(cursor).unwrap().units, []);
    let r = Reaction {
        author: p("+15550142"),
        on: p("m1"),
        emoji: "👍".into(),
        added: true,
        at: at("2026-11-01T08:05:00Z"),
    };
    tx.record_reaction(chat, &r, false).unwrap();
    let moved = tx.moved_since(cursor).unwrap();
    assert_eq!((moved.units, moved.inbound), (vec![u], false));
    let answer = said("m2", "+15550142", "2026-11-01T08:06:00Z", "Yes");
    observe(&tx, chat, Some(u), &kept(&answer)).unwrap();
    assert!(tx.moved_since(cursor).unwrap().inbound);
    let members = tx.members(u).unwrap();
    assert_eq!(members[0].reactions[0].emoji, "👍");
    assert!(!tx.record_reaction(chat, &r, false).unwrap(), "added once");
}

#[test]
fn a_selected_thread_stays_selected_by_its_row() {
    // §AR-store.2: the first selection and the scope version it was made under.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let m = msg("a1@example.com", "bo@example.com", "2026-11-01T08:00:00Z");
    observe(&tx, key, Some(unit), &inbound(&m)).unwrap();
    tx.add_alias(&p("thread-18c2"), key, at("2026-11-01T08:00:00Z"))
        .unwrap();
    tx.mark_selected(key, ScopeVersion(3), at("2026-11-02T08:00:00Z"))
        .unwrap();
    tx.mark_selected(key, ScopeVersion(3), at("2026-11-03T08:00:00Z"))
        .unwrap();
    let rec = tx.conversation_known(key).unwrap();
    assert_eq!(
        rec.selected,
        Some((at("2026-11-02T08:00:00Z"), ScopeVersion(3)))
    );
    let selected = tx.selected_threads(ScopeVersion(3)).unwrap();
    assert_eq!(selected.len(), 1);
    let ids: Vec<String> = selected[0]
        .message_ids
        .iter()
        .map(|i| i.to_string())
        .collect();
    assert_eq!(ids, ["a1@example.com", "thread-18c2"]);
    assert!(!selected[0].retired);
    assert!(tx.selected_threads(ScopeVersion(4)).unwrap().is_empty());
    tx.retire_unit(unit, 1000, at("2026-11-04T08:00:00Z"))
        .unwrap();
    assert!(tx.selected_threads(ScopeVersion(3)).unwrap()[0].retired);
}

#[test]
fn a_merge_and_an_operation_move_the_units_they_touch() {
    // §AR-store.2.2: `account.seq` stamps `merge` and `operation` facts too, and what moved
    // after a cursor is the units those facts touched: a merge both rows' thread units, a
    // mail operation its thread's, an acceptance whose Sent copy no read has shown included.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (a, ua) = mail_thread(&tx, "2026-11-01T08:00:00Z");
    let (b, ub) = mail_thread(&tx, "2026-11-01T08:30:00Z");
    let a1 = msg("a1@example.com", "bo@example.com", "2026-11-01T08:00:00Z");
    observe(&tx, a, Some(ua), &inbound(&a1)).unwrap();
    let b1 = msg("b1@example.com", "bo@example.com", "2026-11-01T08:30:00Z");
    observe(&tx, b, Some(ub), &inbound(&b1)).unwrap();
    let cursor = tx.sequence().unwrap();
    assert_eq!(tx.moved_since(cursor).unwrap().units, []);
    // A new alias joins the two, and no message comes with it.
    tx.merge(b, a, at("2026-11-02T08:00:00Z")).unwrap();
    let moved = tx.moved_since(cursor).unwrap();
    assert_eq!((moved.units, moved.inbound), (vec![ua, ub], false));
    let g = tx.generation(a).unwrap();
    let cursor = tx.sequence().unwrap();
    let n = tx
        .admit(&reply(b, g.0, "Ten.", "2026-11-02T09:00:00Z"))
        .unwrap();
    assert_eq!(tx.moved_since(cursor).unwrap().units, [ua, ub]);
    tx.freeze(n, b"Ten.", Some(&p("<akoe.1@example.org>")))
        .unwrap();
    tx.mark_attempting(n, at("2026-11-02T09:00:00Z")).unwrap();
    let cursor = tx.sequence().unwrap();
    let g = advance(&tx, a);
    tx.record_outcome(
        n,
        Outcome::Accepted,
        None,
        None,
        at("2026-11-02T09:00:01Z"),
        g,
    )
    .unwrap();
    let moved = tx.moved_since(cursor).unwrap();
    assert_eq!((moved.units, moved.inbound), (vec![ua, ub], false));
    // A chat send's operation names the unit its message joined.
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-11-01T08:00:00Z");
    let episode = crate::NewUnit {
        kind: akoe_model::UnitKind::Episode,
        opened_at: at("2026-11-01T08:00:00Z"),
        scope: None,
        mode: None,
        title: None,
        title_from: None,
    };
    let u = tx.open_unit(chat, &episode).unwrap();
    let sent = tx
        .admit(&reply(chat, 0, "Lunch?", "2026-11-02T10:00:00Z"))
        .unwrap();
    tx.set_operation_unit(sent, u).unwrap();
    let cursor = tx.sequence().unwrap();
    tx.mark_attempting(sent, at("2026-11-02T10:00:00Z"))
        .unwrap();
    tx.record_outcome(
        sent,
        Outcome::Rejected,
        None,
        Some("refused"),
        at("2026-11-02T10:00:01Z"),
        None,
    )
    .unwrap();
    assert_eq!(tx.moved_since(cursor).unwrap().units, [u]);
}
