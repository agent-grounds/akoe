//! The fake reader: each read answers as scripted, or finds the standing
//! mailbox, and a held read waits for the test (§AR-networks.2,
//! §AR-testing.2).

use std::time::Duration;

use super::{now, scope};
use akoe_net::observation::ReadFailure;
use akoe_net::settle::{Settle, ThreadRef};
use akoe_net_fake::{FakeNetwork, MemoryCache, fixture};

#[tokio::test]
async fn a_scripted_read_comes_first_then_the_mailbox() {
    let net = FakeNetwork::mail(now());
    net.script()
        .observations
        .push_back(Err(ReadFailure::incomplete("read of Sent")));
    let mut reader = net.adapter_set().reader.unwrap();
    let mut cache = MemoryCache::default();
    let failed = reader.observe(&scope(), &mut cache).await.unwrap_err();
    assert_eq!(failed.to_string(), "read of Sent did not finish");
    let quiet = reader.observe(&scope(), &mut cache).await.unwrap();
    assert!(quiet.conversations.is_empty());
    assert_eq!(quiet.completed_at, now());

    let m = fixture::message(
        "<a1@example.org>",
        "ana@example.org",
        now(),
        "Is it shipped?",
    );
    let thread = fixture::conversation(fixture::mail_thread(&[&m.native_id]), vec![m]);
    net.script().mailbox.push(thread.clone());
    net.advance(Duration::from_secs(90));
    for _ in 0..2 {
        let read = reader.observe(&scope(), &mut cache).await.unwrap();
        assert_eq!(read.conversations, vec![thread.clone()]);
        assert_eq!(read.completed_at, now().plus(Duration::from_secs(90)));
    }
    assert_eq!(net.script().observed.len(), 4);
    assert!(net.script().visible.is_empty());
}

#[tokio::test]
async fn a_held_read_waits_until_released() {
    let net = FakeNetwork::mail(now());
    let release = net.hold_read();
    let mut reader = net.adapter_set().reader.unwrap();
    let read = tokio::spawn(async move {
        let mut cache = MemoryCache::default();
        reader.observe(&scope(), &mut cache).await.is_ok()
    });
    while net.script().observed.is_empty() {
        tokio::task::yield_now().await;
    }
    assert!(!read.is_finished());
    release.go();
    assert!(read.await.unwrap());
}

#[tokio::test]
async fn settle_answers_as_scripted_and_records_the_thread() {
    let net = FakeNetwork::mail(now());
    net.script()
        .settles
        .push_back(Settle::Failed("the search did not finish".into()));
    let mut settler = net.adapter_set().settler.unwrap();
    let thread = ThreadRef {
        conversation: akoe_model::ConversationKey(12),
        message_ids: vec!["<a1@example.org>".parse().unwrap()],
        indexed: vec![],
        archive: Some("Archive".into()),
    };
    assert!(matches!(settler.settle(&thread).await, Settle::Failed(_)));
    assert_eq!(settler.settle(&thread).await, Settle::Settled);
    assert_eq!(net.script().settled.len(), 2);
}
