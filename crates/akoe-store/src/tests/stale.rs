//! The Stale step's fact: each fact records the generation it advanced to,
//! and the first one past a draft's generation is the one named
//! (§AR-ledger.5, §AR-store.3, §AR-store.4).

use akoe_model::diagnosis::StaleCause;
use akoe_model::unit::{Seal, SealReason};
use akoe_model::{Generation, Outcome, UnitKind};

use super::common::{
    advance, at, inbound, kept, mail_thread, msg, observe, p, reply, said, store, stream,
};
use crate::NewUnit;

#[test]
fn a_draft_in_4_is_stale_after_ana_edits_in_3() {
    // §AR-ledger.5's example: the edit in ~3 advances the stream; the refusal names it.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let chat = stream(&tx, "15550142@s.whatsapp.net", "2026-10-01T08:00:00Z");
    let episode = |t: &str| NewUnit {
        kind: UnitKind::Episode,
        opened_at: at(t),
        scope: None,
        mode: None,
        title: None,
        title_from: None,
    };
    let seal = Seal {
        at: at("2026-10-20T08:00:00Z"),
        reason: SealReason::Closed,
    };
    let mut units = Vec::new();
    for n in 1..=3 {
        let u = tx
            .open_unit(chat, &episode("2026-10-01T08:00:00Z"))
            .unwrap();
        let m = said(
            &format!("m{n}"),
            "+15550142",
            "2026-10-01T08:00:00Z",
            "€100",
        );
        observe(&tx, chat, Some(u), &kept(&m)).unwrap();
        tx.seal_unit(u, seal).unwrap();
        units.push(u);
    }
    let u4 = tx
        .open_unit(chat, &episode("2026-11-04T09:30:00Z"))
        .unwrap();
    let lunch = said("m4", "+15550142", "2026-11-04T09:30:00Z", "Lunch?");
    observe(&tx, chat, Some(u4), &kept(&lunch)).unwrap();
    let g = tx.generation(chat).unwrap();
    assert_eq!(g, Generation(4));
    assert!(tx.stale_fact(chat, g).unwrap().is_none());

    let edit = akoe_model::message::Revision {
        message: p("m3"),
        words: Some("€1,000".into()),
        at: at("2026-11-05T08:00:00Z"),
    };
    let e = tx.record_revision(chat, &edit, true).unwrap().unwrap();
    assert_eq!(e.generation, Generation(5));
    let stale = tx.stale_fact(chat, g).unwrap().unwrap();
    assert_eq!(stale.generation, Generation(5));
    assert_eq!(stale.message, None, "its words are stored");
    let StaleCause::Revision {
        author,
        unit,
        words,
        ..
    } = stale.cause
    else {
        panic!("a revision names it: {:?}", stale.cause);
    };
    assert_eq!(author, p("+15550142"));
    assert_eq!(unit.unwrap().to_string(), "15550142@s.whatsapp.net~3");
    assert_eq!(words.as_deref(), Some("€1,000"));
}

#[test]
fn a_mail_fact_is_named_without_words_and_an_acceptance_by_its_number() {
    // §AR-store.4: a mail store holds no words, so the actor reads them by native id.
    let (_dir, mut s) = store();
    let tx = s.begin().unwrap();
    let (key, unit) = mail_thread(&tx, "2026-12-01T08:00:00Z");
    let n = tx
        .admit(&reply(key, 0, "Thanks", "2026-12-01T09:00:00Z"))
        .unwrap();
    tx.mark_attempting(n, at("2026-12-01T09:00:01Z")).unwrap();
    tx.record_outcome(
        n,
        Outcome::Accepted,
        None,
        None,
        at("2026-12-01T09:00:02Z"),
        advance(&tx, key),
    )
    .unwrap();
    let stale = tx.stale_fact(key, Generation(0)).unwrap().unwrap();
    assert_eq!(
        stale.cause,
        StaleCause::Accepted {
            operation: n,
            words: Some("Thanks".into())
        }
    );
    let m = msg("m2@example.com", "bo@example.com", "2026-12-01T10:00:00Z");
    observe(&tx, key, Some(unit), &inbound(&m)).unwrap();
    let stale = tx.stale_fact(key, Generation(1)).unwrap().unwrap();
    assert_eq!(stale.message, Some(p("m2@example.com")));
    assert!(matches!(
        stale.cause,
        StaleCause::Message {
            words: None,
            unit: None,
            ..
        }
    ));
}
