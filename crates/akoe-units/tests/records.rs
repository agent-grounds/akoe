//! The records the cutter is handed: the invariants a loaded stream keeps
//! (§AR-store.2.1), and the facts the owner's identities give a message,
//! from its native ids and never its words (§FS-names.1.6, §FS-names.4.2).

mod fixture;

use akoe_model::message::TaskState;
use akoe_model::{AttentionMode, Seal, SealReason, UnitKind};
use akoe_units::{Message, Placement, Recorded, Stream, StreamError, Unit};
use fixture::{ANA, BO, CY, Fx, OWNER, OWNER_B, n, t};

fn unit(k: u32, open: bool) -> Unit {
    Unit {
        ordinal: n(k),
        kind: UnitKind::Episode,
        opened_at: t("12-01 08:00"),
        mode: None,
        scope: None,
        seal: (!open).then(|| Seal {
            at: t("12-01 20:00"),
            reason: SealReason::Closed,
        }),
    }
}

fn member(id: &str, k: Option<u32>) -> Recorded {
    Recorded {
        message: Message {
            id: id.parse().unwrap(),
            at: t("12-01 09:00"),
            mine: false,
            addresses_owner: false,
            task: None,
            task_since: None,
            in_thread: false,
        },
        unit: k.map(n),
    }
}

#[test]
fn a_loaded_stream_keeps_the_invariants_of_its_units() {
    // §FS-names.1.5: ordinals never reused, one open unit, members of known units only.
    let err = |u, m| Stream::load(u, m, vec![]).unwrap_err();
    assert_eq!(
        err(vec![unit(2, false), unit(2, true)], vec![]),
        StreamError::OrdinalOrder {
            after: n(2),
            found: n(2)
        }
    );
    assert_eq!(
        err(vec![unit(1, true), unit(2, true)], vec![]),
        StreamError::OpenNotNewest(n(1))
    );
    let mut thread = unit(1, false);
    thread.kind = UnitKind::Thread;
    assert_eq!(err(vec![thread], vec![]), StreamError::ThreadUnit(n(1)));
    assert_eq!(
        err(vec![unit(1, false)], vec![member("m1", Some(2))]),
        StreamError::UnknownUnit(n(2))
    );
    assert_eq!(
        err(vec![unit(1, true)], vec![member("m1", None)]),
        StreamError::OpenWithoutMembers(n(1))
    );
    assert_eq!(
        err(vec![], vec![member("m1", None), member("m1", None)]),
        StreamError::Duplicate
    );
    assert!(Stream::load(vec![unit(3, true)], vec![member("m1", Some(3))], vec![]).is_ok());
}

#[test]
fn a_records_error_names_no_network_id() {
    // §FS-privacy.2.3: what may reach a log carries no network id.
    let text = StreamError::Duplicate.to_string() + &StreamError::UnknownUnit(n(4)).to_string();
    assert!(!text.contains("m1") && text.contains("~4"));
    assert_eq!(Placement::Waiting(n(2)).word(), "waiting");
}

#[test]
fn the_owners_message_is_mine_from_any_of_their_accounts() {
    // §FS-names.4.2: a message is the owner's when any of their identities wrote it.
    let fx = Fx::direct();
    assert!(fx.owner.message(&fx.m(OWNER, "12-01 09:00").0).mine);
    assert!(fx.owner.message(&fx.m(OWNER_B, "12-01 09:00").0).mine);
    assert!(!fx.owner.message(&fx.m(ANA, "12-01 09:00").0).mine);
}

#[test]
fn addressing_is_read_from_native_ids_never_words() {
    // §FS-names.1.6: a mention, reply or quote of the owner addresses them; their name does not.
    let fx = Fx::room(AttentionMode::Addressed);
    let reads = |m: fixture::Msg| fx.owner.message(&m.0).addresses_owner;
    let own = "m90".parse().unwrap();
    assert!(reads(fx.m(BO, "12-01 09:00").mention(OWNER_B)));
    assert!(reads(fx.m(BO, "12-01 09:00").reply(&own, OWNER)));
    assert!(!reads(fx.m(BO, "12-01 09:00").mention(CY)));
    assert!(!reads(fx.m(BO, "12-01 09:00").reply(&own, CY)));
    assert!(!reads(
        fx.m(BO, "12-01 09:00").words("+15550100, are you there?")
    ));
    let task = fx
        .owner
        .message(&fx.m(BO, "12-01 09:00").task(TaskState::Open).0);
    assert_eq!((task.task, task.task_since), (Some(TaskState::Open), None));
    let root = fx.m(BO, "12-01 09:00").root();
    assert!(fx.owner.message(&root.0).in_thread);
}

#[test]
fn a_task_on_a_message_the_stream_does_not_hold_changes_nothing() {
    // §FS-names.1.5: only a member's open task holds its unit open.
    let mut stream = Stream::new();
    let id = "m1".parse().unwrap();
    assert!(!stream.set_task(&id, TaskState::Open, Some(t("12-01 09:00"))));
    assert!(stream.messages().is_empty() && stream.newest().is_none());
}
