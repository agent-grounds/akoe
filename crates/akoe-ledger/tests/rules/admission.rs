//! Admission's steps and their order: the lookup before every refusal, then
//! restored, vouch, blocked, stale, used generation, allowed and quota
//! (§AR-ledger.2, §FS-sending.5).

use akoe_ledger::{Admission, Asked};
use akoe_model::{AccountUuid, CalendarDate, Generation, Outcome};

use crate::fixtures::{Harness, answered, assert_accepted, chat_send, refused, reply, send, wa_me};
use crate::world::t;

/// §AR-testing.2's second example and §AR-ledger.2's: operation 7 accepted,
/// operation 10 `unknown`, the keeper's lease lost. A replay of 7 is
/// answered `accepted`, of 10 `unknown`, and a new request is refused as
/// unable to vouch; the fake adapter sees no `attempt` (§FS-sending.5.6).
#[tokio::test]
async fn the_lookup_runs_before_the_lease() {
    let mut h = Harness::new(wa_me(true));
    h.store.state.first_number = 7;
    let ana = h.store.stream("15550142@s.whatsapp.net");
    let seven = reply(ana, 0, "Yes, Friday works");
    assert_accepted(h.press(&seven).await, 7, true);
    h.store.state.first_number = 10;
    h.next_unknown();
    let ten = reply(ana, 1, "Running late?");
    assert_eq!(answered(h.press(&ten).await).outcome, Outcome::Unknown);
    let before = h.attempts();
    h.account.lease_held = false;
    assert_accepted(h.press(&seven).await, 7, false);
    let replay = answered(h.press(&ten).await);
    assert_eq!(replay.outcome, Outcome::Unknown);
    assert_eq!(replay.operation, Some(akoe_model::OperationNumber(10)));
    assert_eq!(
        refused(h.press(&reply(ana, 1, "Running late")).await),
        "cannot vouch it has seen the newest messages"
    );
    assert_eq!(h.attempts(), before);
}

/// §FS-sending.5.6.1: a new chat send on a keeper without its lease is
/// refused like a reply, to a contact whose stream Akoe lacks as to one it
/// has, and nothing is written or sent; with the lease back the same send is
/// admitted.
#[tokio::test]
async fn a_new_chat_send_without_the_lease_is_refused() {
    let mut h = Harness::new(wa_me(false));
    let bo = h.store.stream("15550143@s.whatsapp.net");
    let conversations = h.store.state.conversations.len();
    let to_ana = chat_send("lead-1", "15550142@s.whatsapp.net", "Lunch at 1?");
    let to_bo = chat_send("lead-2", "15550143@s.whatsapp.net", "Lunch at 1?");
    for request in [&to_ana, &to_bo] {
        assert_eq!(
            refused(h.press(request).await),
            "cannot vouch it has seen the newest messages"
        );
    }
    assert_eq!(h.store.state.conversations.len(), conversations);
    assert!(h.store.state.operations.is_empty());
    assert_eq!(h.store.commits, 0);
    assert_eq!(h.attempts(), 0);
    h.account.lease_held = true;
    assert_accepted(h.press(&to_ana).await, 1, true);
    assert_accepted(h.press(&to_bo).await, 2, true);
    assert_eq!(h.store.op(2).conversation, bo);
    assert_eq!(h.attempts(), 2);
}

/// §FS-record.2.3's example: a restored account no person has released holds
/// anything new as `unknown`, naming the copy, and writes nothing, while a
/// replay of an operation accepted before the copy is still answered.
#[tokio::test]
async fn a_restored_account_holds_what_is_new() {
    let mut h = Harness::mail(7);
    let k = h.store.thread_at(3);
    let seven = reply(k, 3, "Thanks, confirmed.");
    assert_accepted(h.press(&seven).await, 7, true);
    h.store.state.restored = Some("2026-10-12".parse::<CalendarDate>().unwrap());
    let commits = h.store.commits;
    let held = answered(h.press(&reply(k, 4, "On my way")).await);
    assert_eq!((held.outcome, held.operation), (Outcome::Unknown, None));
    let note = format!("{:?}", held.note);
    assert!(
        note.contains("Restored") && note.contains("2026-10-12"),
        "{note}"
    );
    assert_accepted(h.press(&seven).await, 7, false);
    // A conversation the copy lacks is held too, never `not-found`.
    let lacked = reply(akoe_model::ConversationKey(99), 1, "Hello");
    assert_eq!(answered(h.press(&lacked).await).operation, None);
    // So is a new key, and lease and refusals come after the hold.
    assert_eq!(
        answered(h.press(&send("lead-1", "Hi")).await).operation,
        None
    );
    assert_eq!(h.store.commits, commits);
    assert_eq!(h.attempts(), 1);
    h.store.state.restored = None;
    assert_eq!(
        h.press(&lacked).await,
        Admission::NoConversation(akoe_model::ConversationKey(99))
    );
}

/// §AR-forge.4: a descriptor of another account, or of a version this Akoe
/// does not know, is refused and nothing is sent.
#[tokio::test]
async fn a_descriptor_of_another_account_or_version_is_refused() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(1);
    let mut other = reply(k, 1, "Thanks");
    if let Asked::Reply { target, .. } = &mut other.asked {
        target.account = AccountUuid::new_random();
    }
    assert_eq!(
        refused(h.press(&other).await),
        "the reply target names another account"
    );
    let mut newer = reply(k, 1, "Thanks");
    if let Asked::Reply { target, .. } = &mut newer.asked {
        target.akoe = 2;
    }
    assert!(refused(h.press(&newer).await).contains("akoe version 2"));
    let error = akoe_model::DescriptorError::UnknownVersion(2);
    assert!(akoe_ledger::refusal_of_descriptor(&error).is_some());
    let error = akoe_model::DescriptorError::Malformed("no akoe version".into());
    assert_eq!(akoe_ledger::refusal_of_descriptor(&error), None);
    assert_eq!(h.attempts(), 0);
}

/// §FS-sending.5.2: an operation still being attempted blocks the thread
/// like an `unknown`, and the blocked test runs before the stale test.
#[tokio::test]
async fn an_attempt_in_flight_blocks_before_stale() {
    let mut h = Harness::mail(12);
    let k = h.store.thread_at(6);
    let Admission::Admitted { number, .. } = h.admit(&reply(k, 6, "See you Monday")) else {
        panic!("not admitted");
    };
    akoe_ledger::mark(&mut h.store, number, t("2026-10-13T15:00:00Z")).unwrap();
    // §FS-sending.5.4's example names operation 12, here through the block.
    assert_eq!(
        refused(h.admit(&reply(k, 6, "See you Tuesday"))),
        "blocked: operation 12 is being attempted"
    );
    h.store
        .observe_at(k, "<x@supplier.example.org>", t("2026-10-13T15:00:01Z"));
    assert_eq!(
        refused(h.admit(&reply(k, 6, "See you Tuesday"))),
        "blocked: operation 12 is being attempted"
    );
}

/// §FS-sending.5.4: a generation another admitted payload uses refuses other
/// words; a `rejected` operation never took effect and frees it.
#[tokio::test]
async fn a_used_generation_refuses_and_a_rejected_one_frees() {
    let mut h = Harness::mail(12);
    let k = h.store.thread_at(6);
    h.next_attempt(akoe_net::send::Attempt::Rejected {
        why: "550 mailbox unavailable".into(),
    });
    answered(h.press(&reply(k, 6, "See you Monday")).await);
    assert_eq!(h.store.generation(k), Generation(6));
    assert_accepted(h.press(&reply(k, 6, "See you Tuesday")).await, 13, true);
    // Defence in depth: an accepted operation always advances the generation,
    // so only a store whose generation lags (a restore's counters, the Open of
    // §FS-record.2.3) reaches this step with another payload at it.
    h.store.state.conversations.get_mut(&k).unwrap().generation = Generation(6);
    assert_eq!(
        refused(h.admit(&reply(k, 6, "See you Wednesday"))),
        "used generation: operation 13 holds generation 6 with other words"
    );
}

/// §FS-sending.8: an account that cannot send, `replies` off, and an `--as`
/// not among the senders are refused, nothing written; `replies` gates only
/// ephor's reply, and a chat account takes no subject.
#[tokio::test]
async fn what_the_account_allows() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(1);
    h.account.replies = false;
    assert_eq!(
        refused(h.admit(&reply(k, 1, "Thanks"))),
        "replies are off on this account"
    );
    assert!(matches!(
        h.admit(&send("lead-1", "Hi")),
        Admission::Admitted { .. }
    ));
    let mut rhei = send("lead-2", "Hi");
    if let Asked::Send { as_project, .. } = &mut rhei.asked {
        *as_project = "rhei".parse().unwrap();
    }
    assert_eq!(
        refused(h.admit(&rhei)),
        "rhei is not among this account's senders"
    );
    h.account.facts.can_send = false;
    assert_eq!(
        refused(h.admit(&send("lead-3", "Hi"))),
        "this account cannot send"
    );
    let mut wa = Harness::new(wa_me(true));
    let mut subject = send("lead-4", "Hi");
    if let Asked::Send { stream, .. } = &mut subject.asked {
        *stream = Some("15550142@s.whatsapp.net".parse().unwrap());
    }
    assert_eq!(
        refused(wa.admit(&subject)),
        "a chat account takes no subject"
    );
}

/// §AR-store.5: a full record quota refuses a new operation, after the
/// lookup; an operation already admitted still records its outcome.
#[tokio::test]
async fn a_full_quota_refuses_what_is_new_only() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(1);
    h.account.quota = Some(2_147_483_648);
    let Admission::Admitted { number, .. } = h.admit(&reply(k, 1, "Thanks")) else {
        panic!("not admitted");
    };
    h.store.state.record_bytes = 2_147_483_648;
    assert_eq!(
        refused(h.admit(&send("lead-1", "Hi"))),
        "record quota 2147483648 bytes reached"
    );
    let account = h.account.clone();
    let sender = h.set.sender.as_deref_mut().unwrap();
    let answer = akoe_ledger::attempt(
        &mut h.store,
        &account,
        sender,
        number,
        &h.clock,
        &mut akoe_ledger::NoKill,
    )
    .await
    .unwrap();
    assert_eq!(answer.outcome, Outcome::Accepted);
    assert_accepted(h.admit(&reply(k, 1, "Thanks")), 1, false);
}

/// §AR-store.5.1: the Admit commit grows the record and is not exempt, so it
/// is checked against the quota once the operation is inserted. A record one
/// byte under its quota is not full and a 10 KB reply passes the Allowed step,
/// but its row would take the record past the quota: nothing is committed,
/// nothing sent, and the refusal names the quota; a new mail creates no
/// conversation. A row that leaves the record at the quota exactly is
/// admitted, and the quota is then full.
#[tokio::test]
async fn an_admission_that_would_pass_the_quota_is_not_committed() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(1);
    h.store.state.record_bytes = 65_535;
    h.store.state.row_bytes = 12_288;
    h.account.quota = Some(65_536);
    let commits = h.store.commits;
    let conversations = h.store.state.conversations.len();
    let long = "Ten crates of seed potatoes, please. ".repeat(280);
    assert_eq!(
        refused(h.press(&reply(k, 1, &long)).await),
        "record quota 65536 bytes reached"
    );
    assert_eq!(
        refused(h.press(&send("lead-1", &long)).await),
        "record quota 65536 bytes reached"
    );
    assert!(h.store.state.operations.is_empty());
    assert_eq!(h.store.state.conversations.len(), conversations);
    assert_eq!(h.store.state.record_bytes, 65_535);
    assert_eq!(h.store.commits, commits);
    assert_eq!(h.attempts(), 0);
    let exact = 65_535 + 12_288;
    h.account.quota = Some(exact);
    assert_accepted(h.press(&reply(k, 1, &long)).await, 1, true);
    assert_eq!(h.store.state.record_bytes, exact);
    assert_eq!(
        refused(h.press(&send("lead-1", "Hi")).await),
        format!("record quota {exact} bytes reached")
    );
    assert_eq!(h.attempts(), 1);
}

/// §AR-networks.4: a mail reply whose newest headers the index lacks runs
/// steps 1 to 7 as a read and asks for them, writing nothing; with the
/// fetched headers the same request is admitted.
#[tokio::test]
async fn a_mail_reply_without_headers_asks_for_them() {
    let mut h = Harness::mail(1);
    let k = h.store.thread_at(1);
    h.store.state.conversations.get_mut(&k).unwrap().headers = None;
    let mut request = reply(k, 1, "Thanks, confirmed.");
    assert_eq!(h.admit(&request), Admission::NeedsHeaders(k));
    assert!(h.store.state.operations.is_empty());
    // A stale request is refused without any headers.
    let stale = reply(k, 0, "Too late");
    assert!(refused(h.admit(&stale)).starts_with("stale: "));
    request.headers = Some(crate::world::supplier_headers());
    assert!(matches!(h.admit(&request), Admission::Admitted { .. }));
}
