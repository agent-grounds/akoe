//! A stream reported in units is one conversation: its operations, its
//! generation and what blocks it belong to the whole stream (§AR-ledger.2,
//! §AR-ledger.3, §AR-ledger.5).

use akoe_ledger::{Admission, Asked};
use akoe_model::{ConversationId, Generation, Outcome};
use akoe_net::send::Attempt;

use crate::fixtures::{Harness, answered, assert_accepted, refused, reply, send, wa_me};
use crate::world::{t, unit};

const ANA: &str = "15550142@s.whatsapp.net";

/// §AR-ledger.2's third example: operation 14, drafted in `~3`, is `unknown`,
/// and the stream has since opened `~4`; a reply drafted in `~4` matches
/// nothing and is refused at the Blocked step, naming operation 14.
#[tokio::test]
async fn an_unknown_from_one_unit_blocks_the_next() {
    let mut h = Harness::new(wa_me(true));
    h.store.state.first_number = 14;
    let ana = h.store.stream(ANA);
    h.store.open_unit(ana, 3);
    h.next_unknown();
    answered(h.press(&reply(ana, 0, "See you Friday")).await);
    assert_eq!(h.store.op(14).unit, Some(unit(ANA, 3)));
    let at = t("2026-10-14T09:05:00Z");
    h.store.observe(
        ana,
        "wa.1",
        ANA,
        at,
        Some("Lunch at 1?"),
        Some(unit(ANA, 4)),
    );
    h.store.open_unit(ana, 4);
    assert_eq!(
        refused(h.press(&reply(ana, 1, "Bring the invoice, please.")).await),
        "blocked: operation 14 may have been accepted"
    );
    assert_eq!(h.attempts(), 1);
}

/// §FS-sending.5.1's second example: "Yes, Friday works" from `~3` is
/// accepted as operation 14 and its acknowledgement lost; Ana's next message
/// opens `~4`. The replay with `~3`'s descriptor is answered with operation
/// 14's acceptance, while a new request on it is refused as stale, naming
/// Ana's message in `~4` (§AR-forge.4).
#[tokio::test]
async fn an_older_units_descriptor_still_finds_its_operation() {
    let mut h = Harness::new(wa_me(true));
    h.store.state.first_number = 14;
    let ana = h.store.stream(ANA);
    h.store.open_unit(ana, 3);
    let saved = reply(ana, 0, "Yes, Friday works");
    assert_accepted(h.press(&saved).await, 14, true);
    let at = t("2026-10-14T09:30:00Z");
    h.store.observe(
        ana,
        "wa.2",
        ANA,
        at,
        Some("Lunch on Friday?"),
        Some(unit(ANA, 4)),
    );
    h.store.open_unit(ana, 4);
    assert_eq!(h.store.generation(ana), Generation(2));
    assert_accepted(h.press(&saved).await, 14, false);
    assert_eq!(
        refused(h.press(&reply(ana, 1, "And dessert?")).await),
        format!("stale: newer message from {ANA} in ~4: \"Lunch on Friday?\"")
    );
    assert_eq!(h.attempts(), 1);
}

/// §AR-ledger.5's first example and §FS-sending.5.3's second: Ana edits a
/// message in `~3`, closed weeks ago; the stream moves to the next generation,
/// and a draft made in `~4` before the edit is refused as stale, naming the
/// edit in `~3`, not her newer message in `~4`.
#[tokio::test]
async fn an_edit_in_an_older_unit_stales_the_newest() {
    let mut h = Harness::new(wa_me(true));
    let ana = h.store.stream(ANA);
    for n in 1..=12 {
        let at = t("2026-10-01T09:00:00Z").plus(std::time::Duration::from_secs(n));
        h.store.observe(
            ana,
            &format!("wa.{n}"),
            ANA,
            at,
            Some("…"),
            Some(unit(ANA, 3)),
        );
    }
    h.store.open_unit(ana, 4);
    assert_eq!(h.store.generation(ana), Generation(12));
    let draft = reply(ana, 12, "Lunch on Friday?");
    let edited = t("2026-11-02T10:00:00Z");
    let g = h
        .store
        .revise(ana, ANA, edited, "€1,000", Some(unit(ANA, 3)));
    assert_eq!(g, Generation(13));
    let at = t("2026-11-02T10:05:00Z");
    h.store.observe(
        ana,
        "wa.13",
        ANA,
        at,
        Some("Lunch at 1?"),
        Some(unit(ANA, 4)),
    );
    assert_eq!(
        refused(h.press(&draft).await),
        format!("stale: {ANA} edited a message in ~3: \"€1,000\"")
    );
}

/// §FS-sending.5.3: a deletion is named by its author, time, unit and the
/// deletion text, never by the deleted words.
#[tokio::test]
async fn a_deletion_is_named_without_its_words() {
    let mut h = Harness::new(wa_me(true));
    let ana = h.store.stream(ANA);
    let at = t("2026-11-02T10:00:00Z");
    h.store.observe(
        ana,
        "wa.1",
        ANA,
        at,
        Some("my new address is"),
        Some(unit(ANA, 1)),
    );
    let deleted = t("2026-11-02T10:01:00Z");
    h.store.delete(ana, ANA, deleted, None, Some(unit(ANA, 1)));
    let refusal = refused(h.press(&reply(ana, 1, "Noted")).await);
    assert_eq!(
        refusal,
        format!(
            "stale: {ANA} deleted a message in ~1 at 2026-11-02T10:01:00Z: \"(message deleted)\""
        )
    );
    assert!(!refusal.contains("address"));
}

/// §AR-ledger.3 and §FS-sending.7: an accepted chat send is recorded as the
/// owner's message, with the unit the cutter gave it, and answers that unit;
/// the keeper's later echo is that row and advances nothing. A send that did
/// not end accepted answers the stream's id.
#[tokio::test]
async fn a_chat_send_joins_a_unit_and_its_echo_moves_nothing() {
    let mut h = Harness::new(wa_me(true));
    h.store.state.own_unit = Some(unit(ANA, 5));
    let mut lunch = send("lunch-1", "Lunch at 1?");
    if let Asked::Send {
        payload, stream, ..
    } = &mut lunch.asked
    {
        payload.subject = None;
        payload.label = None;
        *stream = Some(ANA.parse().unwrap());
    }
    h.next_attempt(Attempt::Accepted {
        network_id: Some("wa.own.1".parse().unwrap()),
    });
    let answer = answered(h.press(&lunch).await);
    assert_eq!(answer.outcome, Outcome::Accepted);
    assert_eq!(
        answer.conversation,
        Some(ConversationId::from(unit(ANA, 5)))
    );
    let ana = h.store.op(1).conversation;
    assert_eq!(h.store.generation(ana), Generation(1));
    let own = &h.store.state.own[0];
    assert_eq!(own.native_id.as_str(), "wa.own.1");
    assert_eq!(own.words.as_deref(), Some("Lunch at 1?"));
    let echo = h.store.observe(
        ana,
        "wa.own.1",
        "15550100@s.whatsapp.net",
        t("2026-10-13T14:00:09Z"),
        None,
        None,
    );
    assert_eq!(echo, None);
    assert_eq!(h.store.generation(ana), Generation(1));
    let mut late = send("lunch-2", "Or at 2?");
    if let Asked::Send {
        payload, stream, ..
    } = &mut late.asked
    {
        payload.subject = None;
        *stream = Some(ANA.parse().unwrap());
    }
    h.next_unknown();
    let answer = answered(h.press(&late).await);
    assert_eq!(
        answer.conversation,
        Some(ConversationId::from(
            ANA.parse::<akoe_model::StreamId>().unwrap()
        ))
    );
    // The stream is blocked now, a send included (§FS-sending.7).
    let mut third = late.clone();
    if let Asked::Send { key, .. } = &mut third.asked {
        *key = "lunch-3".parse().unwrap();
    }
    assert!(matches!(h.press(&third).await, Admission::Refused(_)));
}
