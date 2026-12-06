//! The reader and what Akoe already holds: the mail index it refills and
//! prunes, and the record's selected, retired and held threads
//! (§AR-networks.4, §AR-store.4, §AR-store.2.1).

use akoe_model::message::Attachments;
use akoe_model::scope::{LabelSelection, MailSelection, NetworkScope, ScopeVersion};
use akoe_net::cache::{LabelledThread, ReadCache, SelectedThread};
use akoe_net_fake::MemoryCache;
use akoe_testkit::Mail;

use crate::common::{World, changes, observe, observe_fresh, scope};
use crate::reader::{ana_october, bo_reply};

/// The index spares the next read the header fetch, never the body fetch;
/// deleting it changes no answer (§AR-store.4).
#[tokio::test]
async fn the_mail_index_spares_header_fetches_and_changes_no_answer() {
    let w = World::new().await;
    w.imap.deliver("INBOX", bo_reply(), "2026-11-10T09:14:03Z");
    let s = scope(Some("2026-11-05"), MailSelection::Filtered);
    let mut cache = MemoryCache::default();
    let first = observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(cache.rows.len(), 1);
    let headers_before = w.log().count("UID FETCH 1 (UID FLAGS");
    let second = observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(w.log().count("UID FETCH 1 (UID FLAGS"), headers_before);
    assert_eq!(w.log().count("UID FETCH 1 (UID BODY.PEEK[])"), 2);
    let fresh = observe_fresh(&w, &s).await.unwrap();
    assert_eq!(first.conversations, second.conversations);
    assert_eq!(first.conversations, fresh.conversations);
}

/// A row of an older UIDVALIDITY is dropped and the folder fetched again;
/// a message another client expunged is dropped from the index and not
/// reported (§AR-networks.4).
#[tokio::test]
async fn a_renumbered_folder_and_an_expunged_message_leave_the_index() {
    let w = World::new().await;
    let a = w
        .imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    w.imap.deliver("INBOX", bo_reply(), "2026-11-10T09:14:03Z");
    let s = scope(Some("2026-11-05"), MailSelection::Filtered);
    let mut cache = MemoryCache::default();
    observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(cache.mail_rows("INBOX", 7).unwrap().len(), 2);
    w.imap.expunge("INBOX", a);
    let o = observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(o.conversations[0].messages.len(), 1);
    assert_eq!(cache.mail_rows("INBOX", 7).unwrap().len(), 1);
    assert!(w.log().count(&format!("UID FETCH {a} (UID)")) >= 1);
    w.imap.renumber("INBOX", 70);
    let o = observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(o.conversations[0].messages.len(), 1);
    assert!(cache.mail_rows("INBOX", 7).unwrap().is_empty());
    assert_eq!(cache.mail_rows("INBOX", 70).unwrap().len(), 1);
}

/// A retired thread costs no body fetch until an inbound message joins it;
/// a thread the record holds but does not select is reported unselected,
/// without words (§AR-store.2.1, §FS-record.4.2).
#[tokio::test]
async fn a_retired_thread_comes_back_only_with_new_inbound_mail() {
    let w = World::new().await;
    w.imap
        .deliver("INBOX", ana_october(), "2026-11-06T09:00:00Z");
    let s = scope(Some("2026-11-05"), MailSelection::Filtered);
    let mut cache = MemoryCache::default();
    cache.selected.push((
        ScopeVersion(1),
        SelectedThread {
            conversation: akoe_model::ConversationKey(12),
            message_ids: vec!["<a1@example.org>".parse().unwrap()],
            retired: true,
        },
    ));
    let o = observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(o.conversations.len(), 1);
    assert_eq!(o.conversations[0].messages[0].words, None);
    assert_eq!(w.log().count("UID FETCH 1 (UID BODY.PEEK[])"), 0);
    w.imap.deliver("INBOX", bo_reply(), "2026-11-10T09:14:03Z");
    let o = observe(&w, &s, &mut cache).await.unwrap();
    let c = &o.conversations[0];
    assert_eq!(c.messages.len(), 2);
    assert!(c.messages.iter().all(|m| m.words.is_some()));
}

/// A thread the record holds outside the selection is reported with what
/// the read found and `selected` false (§AR-networks.4 step 4).
#[tokio::test]
async fn a_held_unselected_thread_is_reported_without_words() {
    let w = World::new().await;
    let news = Mail::new()
        .id("<n2@news.example.com>")
        .from("news@news.example.com")
        .header("List-Id", "<weekly.news.example.com>")
        .subject("Weekly")
        .text("This week.")
        .build();
    w.imap.deliver("INBOX", news, "2026-11-11T08:00:00Z");
    let mut cache = MemoryCache::default();
    let id = "<n2@news.example.com>".parse().unwrap();
    cache
        .conversations
        .push((id, akoe_model::ConversationKey(3)));
    let o = observe(
        &w,
        &scope(Some("2026-11-05"), MailSelection::Filtered),
        &mut cache,
    )
    .await
    .unwrap();
    assert_eq!(o.conversations.len(), 1);
    assert!(!o.conversations[0].selected);
    assert_eq!(
        o.conversations[0].messages[0].attachments,
        Attachments::Unknown
    );
}

/// A thread selected earlier of which the listing found nothing starts from
/// the `Message-ID`s the record holds, and is still reported whole
/// (§AR-networks.4 step 5, §FS-record.7.2).
#[tokio::test]
async fn a_selected_thread_older_than_the_start_date_is_still_read() {
    let w = World::new().await;
    w.imap
        .deliver("INBOX", ana_october(), "2026-10-02T09:00:05Z");
    let mut cache = MemoryCache::default();
    cache.selected.push((
        ScopeVersion(1),
        SelectedThread {
            conversation: akoe_model::ConversationKey(4),
            message_ids: vec!["<a1@example.org>".parse().unwrap()],
            retired: false,
        },
    ));
    let s = scope(Some("2026-11-05"), MailSelection::Filtered);
    let o = observe(&w, &s, &mut cache).await.unwrap();
    assert_eq!(o.conversations.len(), 1);
    assert!(o.conversations[0].selected);
    assert!(o.conversations[0].messages[0].words.is_some());
    assert!(changes(&w.log()).is_empty());
}

/// On an account split by label, a read selects only among the threads its
/// scope holds as the record places them: the scope of the threads in no
/// label room leaves out the `suppliers` thread and reads none of its words,
/// and the `suppliers` scope leaves out every other (§AR-networks.4 step 4,
/// §AR-networks.4.1).
#[tokio::test]
async fn a_scope_of_an_account_split_by_label_selects_only_the_threads_it_holds() {
    let w = World::new().await;
    let ana = w
        .imap
        .deliver("INBOX", ana_october(), "2026-11-06T09:00:00Z");
    let quote = Mail::new()
        .id("<q1@supplier.example.org>")
        .from("orders@supplier.example.org")
        .to("owner@example.org")
        .subject("Re: Lead 12")
        .in_reply_to("<s1@example.org>")
        .references("<s1@example.org>")
        .text("Four euros a crate.")
        .build();
    let q = w.imap.deliver("INBOX", quote, "2026-11-07T09:00:00Z");
    let mut cache = MemoryCache::default();
    cache.labelled.push(LabelledThread {
        conversation: akoe_model::ConversationKey(3),
        label: "suppliers".into(),
        message_ids: vec!["<s1@example.org>".parse().unwrap()],
    });
    let split = |labels: LabelSelection| {
        let mut s = scope(Some("2026-11-05"), MailSelection::Filtered);
        if let NetworkScope::Mail(m) = &mut s.network {
            m.labels = labels;
        }
        s
    };
    let selected = |o: &akoe_net::observation::Observation| -> Vec<String> {
        o.conversations
            .iter()
            .filter(|c| c.selected)
            .flat_map(|c| c.messages.iter().map(|m| m.native_id.as_str().to_owned()))
            .collect()
    };
    let o = observe(&w, &split(LabelSelection::NoRoom), &mut cache)
        .await
        .unwrap();
    assert_eq!(selected(&o), ["<a1@example.org>"]);
    assert_eq!(
        w.log().count(&format!("UID FETCH {q} (UID BODY.PEEK[])")),
        0
    );
    let rooms = LabelSelection::Rooms(vec!["suppliers".into()]);
    let o = observe(&w, &split(rooms), &mut cache).await.unwrap();
    assert_eq!(selected(&o), ["<q1@supplier.example.org>"]);
    assert_eq!(
        w.log().count(&format!("UID FETCH {ana} (UID BODY.PEEK[])")),
        1
    );
}
