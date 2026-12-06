//! A mail account's ledger on its SQLite store: a new mail creates its
//! thread, a reply finds its headers in the index, a stale draft names what
//! moved, and a refusal writes nothing (§AR-ledger.2, §AR-ledger.3,
//! §AR-store.3).

use akoe_daemon::ledger_store::LedgerDb;
use akoe_ledger::{Admission, Asked, Clock, LedgerStore, LedgerTx, admit, follow_up, mark, record};
use akoe_model::{Generation, OperationNumber, OperationState, Outcome, Room};
use akoe_net::send::Attempt;
use akoe_store::FollowUpKind;

use crate::{Harness, answered, refused, reply, send};

/// A new mail is admitted in one transaction with its thread, its issued id
/// and its `Message-ID` as an alias; its acceptance advances the thread once,
/// owes a Sent filing and sets the label room; the same request again is
/// answered from the record with no second submission (§AR-ledger.2 step 8,
/// §AR-ledger.3, §AR-store.3).
#[tokio::test]
async fn a_new_mail_is_admitted_attempted_and_answered_again_from_the_record() {
    let mut h = Harness::mail();
    let request = send("order-12", "Ten crates, please.");
    let first = answered(h.press(&request).await);
    assert_eq!(first.outcome, Outcome::Accepted);
    assert_eq!(first.operation, Some(OperationNumber(1)));
    assert!(first.attempted_now);

    {
        let tx = h.store.read().unwrap();
        let op = tx.operation(OperationNumber(1)).unwrap().unwrap();
        assert_eq!(op.state, OperationState::Accepted);
        assert_eq!(op.advanced, Some(Generation(1)));
        assert_eq!(op.project.as_ref().map(|p| p.as_str()), Some("crop-warden"));
        let message_id = op.native_id.clone().unwrap();
        assert_eq!(
            tx.conversation_of(&message_id).unwrap(),
            Some(op.conversation)
        );
        let conversation = tx.conversation_known(op.conversation).unwrap();
        assert_eq!(conversation.generation, Generation(1));
        assert_eq!(
            conversation.room,
            Some(Room::Mail {
                address: "owner@example.org".into(),
                label: "suppliers".into(),
            })
        );
        let pending = tx.pending_follow_ups().unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].kind, FollowUpKind::SentFiling);
        assert_eq!(pending[0].target, "Sent");
    }

    let again = answered(h.press(&request).await);
    assert_eq!(again.operation, Some(OperationNumber(1)));
    assert!(!again.attempted_now);
    assert_eq!(h.net.submissions().len(), 1);

    let changed = send("order-12", "Twelve crates, please.");
    let why = refused(h.press(&changed).await);
    assert!(why.contains("operation 1"), "{why}");
    assert_eq!(h.net.submissions().len(), 1);
}

/// A follow-up pass hands the Sent filing to the sender's `follow_up`, never
/// to `attempt`, and marks it done (§AR-ledger.3).
#[tokio::test]
async fn a_follow_up_is_done_without_submitting_again() {
    let mut h = Harness::mail();
    answered(h.press(&send("order-12", "Ten crates, please.")).await);
    let sender = h.set.sender.as_deref_mut().unwrap();
    let mut db = akoe_daemon::ledger_store::LedgerDb::new(&mut h.store, &h.clock, h.side.clone());
    let pass = follow_up::pass(&mut db, sender, &h.clock).await.unwrap();
    assert_eq!((pass.done, pass.pending), (1, 0));
    assert!(
        h.store
            .read()
            .unwrap()
            .pending_follow_ups()
            .unwrap()
            .is_empty()
    );
    assert_eq!(h.net.submissions().len(), 1);
}

/// A reply is rendered against the newest message's headers from the mail
/// index; its acceptance advances the thread, and a draft from before the
/// supplier's next message is refused stale, naming that message, with
/// nothing submitted (§AR-ledger.2 step 5, §AR-ledger.5, §AR-networks.4).
#[tokio::test]
async fn a_reply_advances_the_thread_and_a_stale_draft_names_the_message() {
    let mut h = Harness::mail();
    let key = h.thread(&["<a1@supplier.example.org>"], true);
    assert_eq!(h.generation(key), Generation(1));
    let yes = reply(&h, key, 1, "Yes, ten crates.");
    let first = answered(h.press(&yes).await);
    assert_eq!(first.outcome, Outcome::Accepted);
    assert_eq!(h.generation(key), Generation(2));

    h.observe(key, "<a2@supplier.example.org>", 30, true);
    assert_eq!(h.generation(key), Generation(3));
    let late = reply(&h, key, 2, "And on Friday?");
    let why = refused(h.press(&late).await);
    assert!(
        why.starts_with("stale: newer message from orders@supplier.example.org"),
        "{why}"
    );
    assert_eq!(h.net.submissions().len(), 1);

    let replay = answered(h.press(&yes).await);
    assert_eq!(replay.operation, first.operation);
    assert!(!replay.attempted_now);
}

/// A refusal leaves the store as it was, and a reply whose newest message
/// the index lacks asks for its headers before anything is written
/// (§AR-ledger.2, §AR-networks.4).
#[tokio::test]
async fn a_refusal_and_a_missing_header_write_nothing() {
    let mut h = Harness::mail();
    let key = h.thread(&["<a1@supplier.example.org>"], false);
    let before = h.sequence();

    let nowhere = akoe_model::ConversationKey(99);
    let unknown = reply(&h, nowhere, 0, "Hello?");
    assert!(matches!(h.press(&unknown).await, Admission::NoConversation(k) if k == nowhere));

    let request = reply(&h, key, 1, "Yes, ten crates.");
    let mut db = akoe_daemon::ledger_store::LedgerDb::new(&mut h.store, &h.clock, h.side.clone());
    let sender = h.set.sender.as_deref();
    let admission = admit(&mut db, &h.account, sender, &request, h.clock.now()).unwrap();
    assert!(matches!(admission, Admission::NeedsHeaders(k) if k == key));
    assert_eq!(h.sequence(), before);
    assert!(
        h.store
            .read()
            .unwrap()
            .operation(OperationNumber(1))
            .unwrap()
            .is_none()
    );
}

/// The Admit commit is held to the quota on the file itself (§AR-store.5.1):
/// with the quota one byte above the record, which is not full and not on a
/// page boundary, a 10 KB reply passes the Allowed step, but the pages its
/// operation adds would pass the quota. The transaction is rolled back, the
/// refusal names the quota, and nothing reaches the network.
#[tokio::test]
async fn an_admission_that_would_pass_the_quota_is_rolled_back() {
    let mut h = Harness::mail();
    let key = h.thread(&["<a1@supplier.example.org>"], true);
    let bytes = h.store.record_bytes().unwrap();
    let before = h.sequence();
    h.account.quota = Some(bytes + 1);
    let long = "Ten crates of seed potatoes, please. ".repeat(280);
    let request = reply(&h, key, 1, &long);
    assert_eq!(
        refused(h.press(&request).await),
        format!("record quota {} bytes reached", bytes + 1)
    );
    assert_eq!(h.store.record_bytes().unwrap(), bytes);
    assert_eq!(h.sequence(), before);
    assert!(
        h.store
            .read()
            .unwrap()
            .operation(OperationNumber(1))
            .unwrap()
            .is_none()
    );
    assert_eq!(h.net.submissions().len(), 0);
}

/// The disagreeing case, decided for the ledger (§AR-ledger.5.1): Akoe's own
/// mail read back from Sent after the mark and before its outcome is recorded
/// is that message's first observation, so the read advances the thread and
/// links the message to its operation, and the acceptance recorded after it
/// advances nothing. The message counts once, on the real store.
#[tokio::test]
async fn own_mail_read_back_before_its_outcome_advances_the_thread_once() {
    let mut h = Harness::mail();
    let k = h.thread(&["<m1@supplier.example.org>"], true);
    assert_eq!(h.generation(k), Generation(1));
    let now = h.clock.now();
    let request = reply(&h, k, 1, "Ten crates.");
    let (account, sender) = (h.account.clone(), h.set.sender.take());
    let admitted = admit(&mut h.db(), &account, sender.as_deref(), &request, now);
    let Admission::Admitted { number, .. } = admitted.unwrap() else {
        panic!("not admitted");
    };
    let now = h.clock.now();
    let frozen = mark(&mut h.db(), number, now).unwrap();
    let message_id = frozen.native_id.unwrap();

    let back = h.observe_from(k, message_id.as_str(), "owner@example.org", 5, false);
    assert_eq!(
        (back.generation, back.operation),
        (Some(Generation(2)), Some(number))
    );
    let now = h.clock.now();
    let accepted = Attempt::Accepted { network_id: None };
    record(&mut h.db(), &account, number, &accepted, now).unwrap();

    assert_eq!(h.generation(k), Generation(2));
    let tx = h.store.read().unwrap();
    let op = tx.operation(number).unwrap().unwrap();
    assert_eq!((op.state, op.advanced), (OperationState::Accepted, None));
    drop(tx);
    // Read back again on the next refresh, it is held and moves nothing.
    let again = h.observe_from(k, message_id.as_str(), "owner@example.org", 5, false);
    assert_eq!((again.new, again.generation), (false, None));
    assert_eq!(h.generation(k), Generation(2));
}

/// A label that names no room, such as an empty one, places nothing: noting
/// it never fails the transaction, so the Record of an operation the network
/// accepted and a finding of `sent` never depend on the label's spelling
/// (§AR-ledger.3.1, §FS-names.3.1).
#[tokio::test]
async fn a_label_that_names_no_room_places_nothing_and_fails_no_record() {
    let mut h = Harness::mail();
    let mut request = send("order-12", "Ten crates, please.");
    if let Asked::Send { payload, .. } = &mut request.asked {
        payload.label = None;
    }
    answered(h.press(&request).await);
    let key = {
        let tx = h.store.read().unwrap();
        tx.operation(OperationNumber(1))
            .unwrap()
            .unwrap()
            .conversation
    };
    let mut db = LedgerDb::new(&mut h.store, &h.clock, h.side.clone());
    let mut tx = db.begin().unwrap();
    tx.note_label(key, "").unwrap();
    // The Record reads the thread back in the same transaction.
    assert!(tx.conversation(key).unwrap().is_some());
    tx.commit().unwrap();
    let tx = h.store.read().unwrap();
    assert_eq!(tx.conversation_known(key).unwrap().room, None);
}
