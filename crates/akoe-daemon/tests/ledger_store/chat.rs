//! Akoe's own chat message on the SQLite store: recorded with its outcome as
//! the owner's, advancing nothing itself, and placed by the cutter in the
//! same transaction (§AR-ledger.3, §AR-store.2.1).

use akoe_daemon::ledger_store::{AccountSide, Cutting};
use akoe_ledger::{Account, Asked, Filing};
use akoe_model::message::{Addressing, Attachments, ObservedMessage};
use akoe_model::network::Shape;
use akoe_model::{
    AccountUuid, ConversationKey, Generation, Network, OperationNumber, Outcome, SealReason,
    TimePrecision, UnitKey, UnitKind, UnitOrdinal,
};
use akoe_net::facts::{EditReporting, NetworkFacts, WordsKept};
use akoe_store::{ConversationVenue, NewConversation, NewMessage, NewUnit};
use akoe_units::Reading;

use crate::{Harness, answered, id, send, t};

const ANA: &str = "15550142@s.whatsapp.net";

/// `wa-me`, a keeper holding its lease, whose words the record keeps.
fn wa_me(uuid: AccountUuid) -> Account {
    Account {
        facts: NetworkFacts {
            network: Network::WhatsApp,
            shape: Shape::Keeper,
            can_send: true,
            can_settle: false,
            has_tasks: false,
            edits: EditReporting::Live,
            deletions: EditReporting::Live,
            reports_reactions: true,
            observes_attachments: true,
            issues_links: false,
            words: WordsKept::Record,
            precision: TimePrecision::Seconds,
        },
        name: "wa-me".parse().unwrap(),
        lease_held: true,
        from: "15550100@s.whatsapp.net".parse().unwrap(),
        owner: vec!["15550100@s.whatsapp.net".parse().unwrap()],
        filing: Filing::default(),
        ..crate::mail_me(uuid)
    }
}

/// Ana's direct stream, with her message at 13:00 in its open episode `~1`.
fn ana_stream(h: &mut Harness) -> ConversationKey {
    let at = t("2026-10-13T13:00:00Z");
    let message = ObservedMessage {
        native_id: id("wa.ana.1"),
        author: ANA.parse().unwrap(),
        author_name: Some("Ana".into()),
        sent_at: at,
        received_at: None,
        words: Some("Lunch on Friday?".into()),
        attachments: Attachments::Known(vec![]),
        addressing: Addressing::default(),
        task: None,
        thread_mark: None,
        recipients: None,
    };
    let tx = h.store.begin().unwrap();
    let key = tx
        .create_conversation(&NewConversation {
            venue: ConversationVenue::Stream(ANA.parse().unwrap()),
            room: None,
            parent_unknown: false,
            first_seen: at,
        })
        .unwrap()
        .key;
    let new = NewMessage {
        message: &message,
        mine: false,
        addresses_owner: true,
        keep_words: true,
    };
    // Ana's message is the stream's first fact: the ledger's rule advances it to 1.
    tx.set_generation(key, Generation(1)).unwrap();
    let recorded = tx
        .record_message(key, None, &new, Some(Generation(1)))
        .unwrap();
    let unit = tx
        .open_unit(
            key,
            &NewUnit {
                kind: UnitKind::Episode,
                opened_at: at,
                scope: None,
                mode: None,
                title: Some("Ana: Lunch on Friday?".into()),
                title_from: Some(recorded.id),
            },
        )
        .unwrap();
    tx.join_unit(recorded.id, unit).unwrap();
    tx.commit().unwrap();
    key
}

/// The owner's chat send to Ana under `key`.
fn to_ana(key: &str, body: &str) -> akoe_ledger::Request {
    let mut request = send(key, body);
    if let Asked::Send {
        payload, stream, ..
    } = &mut request.asked
    {
        payload.to = vec![ANA.into()];
        payload.subject = None;
        payload.label = None;
        *stream = Some(ANA.parse().unwrap());
    }
    request
}

fn unit(n: u32) -> UnitKey {
    UnitKey::new(ANA.parse().unwrap(), UnitOrdinal::new(n).unwrap())
}

/// The owner's answer an hour after Ana's message joins her open episode
/// `~1`; once the owner's last word has stood the quiet period, the next send
/// seals `~1` as `closed` and opens `~2`. Each acceptance advances the
/// stream once, and the owner's message row advances nothing (§AR-ledger.3,
/// §AR-ledger.5, §FS-names.1.5).
#[tokio::test]
async fn the_owners_message_is_recorded_and_cut_in_the_record_transaction() {
    let side = AccountSide {
        mail_address: None,
        cutting: Some(Cutting {
            reading: Reading::direct(),
            vouched: Some(t("2026-12-31T00:00:00Z")),
            words: WordsKept::Record,
        }),
        ..AccountSide::default()
    };
    let mut h = Harness::new(wa_me, side);
    let ana = ana_stream(&mut h);
    assert_eq!(h.generation(ana), Generation(1));

    let first = answered(h.press(&to_ana("lunch-1", "Friday works.")).await);
    assert_eq!(first.outcome, Outcome::Accepted);
    assert_eq!(h.generation(ana), Generation(2));
    let own_at = {
        let tx = h.store.read().unwrap();
        let op = tx.operation(OperationNumber(1)).unwrap().unwrap();
        assert_eq!(tx.unit_key(op.unit.unwrap()).unwrap(), Some(unit(1)));
        let own = tx.messages_of(ana).unwrap().pop().unwrap();
        assert!(own.mine);
        assert_eq!(own.operation, Some(OperationNumber(1)));
        assert_eq!(own.generation, None);
        assert_eq!(own.words.as_deref(), Some("Friday works."));
        assert_eq!(own.unit, op.unit);
        own.sent_at
    };

    *h.clock.0.lock().unwrap() = t("2026-10-14T09:00:00Z");
    answered(h.press(&to_ana("lunch-2", "See you at one.")).await);
    assert_eq!(h.generation(ana), Generation(3));
    let tx = h.store.read().unwrap();
    let op = tx.operation(OperationNumber(2)).unwrap().unwrap();
    assert_eq!(tx.unit_key(op.unit.unwrap()).unwrap(), Some(unit(2)));
    let units = tx.units_of(ana).unwrap();
    assert_eq!(units.len(), 2);
    let seal = units[0].seal.unwrap();
    assert_eq!(seal.reason, SealReason::Closed);
    assert_eq!(seal.at, own_at.plus(akoe_units::DEFAULT_QUIET));
    assert!(units[1].seal.is_none());
}
