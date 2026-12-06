//! The fake sender: one attempt is one submission, a fault is classified by
//! where it fell, a hang holds until the test answers it, and a reply's
//! headers are read from the mailbox (§AR-networks.2, §AR-networks.4,
//! §AR-testing.2).

use super::{now, reply, send};
use akoe_model::diagnosis::Refusal;
use akoe_model::message::Recipients;
use akoe_model::{NativeId, OperationNumber, Outcome};
use akoe_net::conformance::SendFault;
use akoe_net::send::{Attempt, FollowUp, FollowUpKind};
use akoe_net_fake::{FakeNetwork, fixture};

#[tokio::test]
async fn one_attempt_is_one_submission_whatever_it_answers() {
    let net = FakeNetwork::mail(now());
    net.script().attempts.push_back(Attempt::Unknown {
        why: "reset after the final .".into(),
    });
    let mut set = net.adapter_set();
    let sender = set.sender.as_mut().unwrap();
    let frozen = sender.render(&reply(7)).unwrap();
    assert_eq!(
        frozen.native_id.as_ref().unwrap().to_string(),
        "<fake.7.1@example.org>"
    );
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Unknown);
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Accepted);
    assert_eq!(net.submissions().len(), 2);
    assert!(set.keeper.is_none() && set.settler.is_some());
}

#[tokio::test]
async fn a_fault_is_classified_by_where_it_fell() {
    // §FS-sending.2's example: refused before MAIL FROM, 550 to the data, timeout after `.`.
    let net = FakeNetwork::mail(now());
    let mut sender = net.adapter_set().sender.unwrap();
    for (n, point) in (1..).zip(SendFault::ALL) {
        net.fault(point);
        let reached = net.reached().len();
        let frozen = sender.render(&send(n)).unwrap();
        let attempt = sender.attempt(&frozen).await;
        assert_eq!(attempt.outcome(), point.outcome(), "{point:?}");
        let arrived = net.reached().len() - reached;
        assert_eq!(arrived, usize::from(point.submits()), "{point:?}");
    }
    assert_eq!(net.submissions().len(), SendFault::ALL.len());
    assert_eq!(net.reached().len(), 4);
}

#[tokio::test]
async fn plays_come_before_plain_outcomes_in_the_order_pushed() {
    let net = FakeNetwork::mail(now());
    net.script().attempts.push_back(Attempt::Rejected {
        why: "550 at RCPT TO".into(),
    });
    let id: NativeId = "<net.1@example.org>".parse().unwrap();
    net.accept(Some(id.clone()));
    net.unknown("reset after the final .");
    let mut sender = net.adapter_set().sender.unwrap();
    let frozen = sender.render(&reply(1)).unwrap();
    assert_eq!(
        sender.attempt(&frozen).await,
        Attempt::Accepted {
            network_id: Some(id)
        }
    );
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Unknown);
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Rejected);
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Accepted);
}

#[tokio::test]
async fn a_hang_holds_the_attempt_until_the_test_answers_it() {
    let net = FakeNetwork::mail(now());
    let release = net.hang();
    let mut sender = net.adapter_set().sender.unwrap();
    let frozen = sender.render(&reply(10)).unwrap();
    let attempt = tokio::spawn(async move { sender.attempt(&frozen).await });
    while net.submissions().is_empty() {
        tokio::task::yield_now().await;
    }
    assert!(!attempt.is_finished());
    assert_eq!(net.reached().len(), 1);
    release.release(Attempt::Accepted { network_id: None });
    assert_eq!(attempt.await.unwrap().outcome(), Outcome::Accepted);

    // A hang the test lets go of ends unknown, as the adapter's timeout would.
    let dropped = net.hang();
    let mut sender = net.adapter_set().sender.unwrap();
    let frozen = sender.render(&reply(11)).unwrap();
    drop(dropped);
    assert_eq!(sender.attempt(&frozen).await.outcome(), Outcome::Unknown);
}

#[tokio::test]
async fn a_render_refuses_once_when_scripted_and_a_follow_up_submits_nothing() {
    let net = FakeNetwork::mail(now());
    net.script()
        .render_refusals
        .push_back(Refusal::Unrenderable("no headers".into()));
    let mut sender = net.adapter_set().sender.unwrap();
    assert!(sender.render(&reply(1)).is_err());
    let frozen = sender.render(&reply(1)).unwrap();
    net.script()
        .follow_ups
        .push_back(Err(akoe_net::send::Transient("APPEND cut off".into())));
    let filing = FollowUp {
        operation: OperationNumber(1),
        kind: FollowUpKind::SentFiling {
            folder: "Sent".into(),
        },
        frozen,
    };
    assert!(sender.follow_up(&filing).await.is_err());
    assert!(sender.follow_up(&filing).await.is_ok());
    assert_eq!(net.script().followed_up.len(), 2);
    assert!(net.submissions().is_empty());
}

#[tokio::test]
async fn a_mail_sender_reads_a_standing_message_s_headers_and_words() {
    // §AR-networks.4: a reply's header fetch, and a stale refusal's words, read the server.
    use akoe_net_fake::fixture::{conversation, mail_thread, message};
    let net = FakeNetwork::mail(now());
    let id: NativeId = "<o1@supplier.example.org>".parse().unwrap();
    let mut m = message(id.as_str(), "Orders@Supplier.example.org", now(), "€1,000");
    m.recipients = Some(Recipients {
        to: vec!["Owner@example.org".into()],
        cc: vec!["sales@supplier.example.org".into()],
        bcc: vec![],
    });
    net.script()
        .mailbox
        .push(conversation(mail_thread(&[&id]), vec![m]));
    let mut sender = net.adapter_set().sender.unwrap();
    let headers = sender.headers_of(&id).await.unwrap().unwrap();
    assert_eq!(headers.message_id.as_ref(), Some(&id));
    assert_eq!(headers.from, ["orders@supplier.example.org"]);
    assert_eq!(headers.to, ["owner@example.org"]);
    assert_eq!(headers.cc, ["sales@supplier.example.org"]);
    assert_eq!(sender.words_of(&id).await.as_deref(), Some("€1,000"));
    let gone: NativeId = "<o9@supplier.example.org>".parse().unwrap();
    assert_eq!(
        sender.headers_of(&gone).await.unwrap(),
        None,
        "not on the server"
    );
    assert_eq!(sender.words_of(&gone).await, None);
    assert!(net.submissions().is_empty(), "a read submits nothing");
}

#[tokio::test]
async fn a_reply_reads_the_newest_message_s_headers_from_the_mailbox() {
    // §AR-networks.4: the fake keeps no mail index, so a reply asks its sender.
    let net = FakeNetwork::mail(now());
    let first = fixture::message("<b1@example.com>", "Bo@Example.com", now(), "Crates?");
    let mut second = fixture::message("<a2@example.org>", "owner@example.org", now(), "Ten.");
    second.recipients = Some(Recipients {
        to: vec!["Bo@Example.com".into()],
        cc: vec!["cy@example.com".into()],
        bcc: vec![],
    });
    let ids = [&first.native_id, &second.native_id];
    let thread = fixture::conversation(fixture::mail_thread(&ids), vec![first, second]);
    net.script().mailbox.push(thread);
    let mut sender = net.adapter_set().sender.unwrap();
    let id: NativeId = "<a2@example.org>".parse().unwrap();
    let headers = sender.headers_of(&id).await.unwrap().unwrap();
    let b1: NativeId = "<b1@example.com>".parse().unwrap();
    assert_eq!(headers.message_id, Some(id));
    assert_eq!(headers.references, std::slice::from_ref(&b1));
    assert_eq!(headers.in_reply_to, [b1]);
    assert_eq!(headers.from, ["owner@example.org"]);
    assert_eq!(headers.to, ["bo@example.com"]);
    assert_eq!(headers.cc, ["cy@example.com"]);
    let gone: NativeId = "<gone@example.org>".parse().unwrap();
    assert_eq!(
        sender.headers_of(&gone).await.unwrap(),
        None,
        "a message the server lacks"
    );
    assert!(net.submissions().is_empty(), "a read submits nothing");
}

#[tokio::test]
async fn a_held_header_read_finishes_or_fails_as_it_is_released() {
    // §AR-networks.4: a header read that does not finish fails, as a step that timed out.
    use akoe_net_fake::fixture::{conversation, mail_thread, message};
    let net = FakeNetwork::mail(now());
    let id: NativeId = "<o1@supplier.example.org>".parse().unwrap();
    let m = message(id.as_str(), "orders@supplier.example.org", now(), "Crates?");
    net.script()
        .mailbox
        .push(conversation(mail_thread(&[&id]), vec![m]));
    let (finishes, fails) = (net.hold_headers(), net.hold_headers());
    let mut first = net.adapter_set().sender.unwrap();
    let mut second = first.share().unwrap();
    let (a, b) = (id.clone(), id.clone());
    let first = tokio::spawn(async move { first.headers_of(&a).await });
    while net.script().header_holds.len() > 1 {
        tokio::task::yield_now().await;
    }
    let second = tokio::spawn(async move { second.headers_of(&b).await });
    while !net.script().header_holds.is_empty() {
        tokio::task::yield_now().await;
    }
    fails.release(false);
    finishes.release(true);
    assert!(second.await.unwrap().is_err(), "released unfinished");
    let headers = first.await.unwrap().unwrap().unwrap();
    assert_eq!(headers.message_id, Some(id));
}
