//! What still finds an operation: a caller key after a purge took its words,
//! a descriptor after an identity reset, and a `--reply-to` send's own key
//! (§AR-ledger.2 step 1, §AR-store.3, §AR-store.5).

use akoe_ledger::{Admission, Asked, Request};
use akoe_model::ConversationId;

use crate::fixtures::{Harness, assert_accepted, descriptor, refused, reply, send};
use crate::world::t;

fn reply_to(
    key: &str,
    body: &str,
    conversation: akoe_model::ConversationKey,
    generation: u64,
) -> Request {
    let mut request = send(key, body);
    if let Asked::Send { payload, .. } = &mut request.asked {
        payload.to.clear();
        payload.subject = None;
        payload.label = None;
        payload.reply_to = Some(descriptor(conversation, generation));
    }
    request
}

/// §AR-store.5 and §FS-record.4.2: a purge keeps each operation's identity
/// hash, so an identical request is still found after its words are gone; a
/// different one under the key is refused naming no part.
#[tokio::test]
async fn a_purged_operation_is_still_found_by_its_hash() {
    let mut h = Harness::mail(41);
    let lead = send("lead-12-outreach-1", "40 sacks");
    assert_accepted(h.press(&lead).await, 41, true);
    let op = h.store.state.operations.values_mut().next().unwrap();
    op.payload = None;
    op.frozen = None;
    assert_accepted(h.press(&lead).await, 41, false);
    assert_eq!(
        refused(h.press(&send("lead-12-outreach-1", "50 sacks")).await),
        "key lead-12-outreach-1 is operation 41 with a different payload"
    );
    assert_eq!(h.attempts(), 1);
}

/// §FS-sending.10.2's example: after an identity reset gives the account's
/// conversations new row names, a second press on a draft made before the
/// reset is answered with operation 41's acceptance and sends nothing,
/// because the descriptor carries the internal key (§AR-store.2).
#[tokio::test]
async fn an_identity_reset_keeps_the_ledger() {
    let mut h = Harness::mail(41);
    let k = h.store.thread_at(2);
    let draft = reply(k, 2, "Confirmed for Monday");
    assert_accepted(h.press(&draft).await, 41, true);
    let reset: ConversationId = format!("k{}b", k.get()).parse().unwrap();
    h.store.state.conversations.get_mut(&k).unwrap().reported = reset;
    assert_accepted(h.press(&draft).await, 41, false);
    assert_eq!(h.attempts(), 1);
}

/// §FS-sending.7: a `--reply-to` send is admitted by its descriptor's
/// generation, so the stale test applies to it, and its key's own lookup
/// still answers it once the conversation has moved on.
#[tokio::test]
async fn a_reply_to_send_is_admitted_by_its_descriptor() {
    let mut h = Harness::mail(50);
    let k = h.store.thread_at(2);
    let follow = reply_to("lead-12-follow-up", "Any news on the sacks?", k, 2);
    assert_accepted(h.press(&follow).await, 50, true);
    assert_eq!(h.store.op(50).generation, Some(akoe_model::Generation(2)));
    // Its `Message-ID` joins the conversation's aliases, as a reply's does.
    let id = h.store.op(50).native_id.clone().unwrap();
    assert_eq!(h.store.state.conversations[&k].aliases, vec![id]);
    h.store.observe_at(
        k,
        "<answer@supplier.example.org>",
        t("2026-10-15T09:00:00Z"),
    );
    assert_accepted(h.press(&follow).await, 50, false);
    let late = reply_to("lead-12-follow-up-2", "And the invoice?", k, 2);
    assert!(refused(h.press(&late).await).starts_with("stale: operation 50 was accepted"));
    let missing = reply_to("lead-13", "Hello", akoe_model::ConversationKey(99), 1);
    assert_eq!(
        h.press(&missing).await,
        Admission::NoConversation(akoe_model::ConversationKey(99))
    );
    assert_eq!(h.attempts(), 1);
}
