//! A native task a read reports on a stream, as the cutter is handed it in
//! the read's one transaction (§AR-overview.4.1): the network gives no time
//! for a resolution, so a close is dated at the quiet's end, never when Akoe
//! noticed the task resolved (§FS-names.1.5.1).

use akoe_config::{Config, Layout};
use akoe_daemon::ledger_store::{AccountSide, LedgerDb};
use akoe_daemon::read::record::{self, Recording};
use akoe_ledger::{LedgerStore, LedgerTx};
use akoe_model::message::{ObservedMessage, TaskState};
use akoe_model::{PersonId, SealReason, Timestamp, UnitOrdinal};
use akoe_net::facts::WordsKept;
use akoe_net::observation::ObservedConversation;
use akoe_net_fake::fixture::{conversation, direct, message};
use akoe_store::Store;
use akoe_units::Moment;

use crate::{Ticking, t};

const ANA: &str = "15550142@s.whatsapp.net";
const OWNER: &str = "15550100@s.whatsapp.net";

const MAIN: &str = "accounts = [\"wa-me\"]\n";
const WA_ME: &str = r#"network = "whatsapp"
identity = "+15550100"

[[scope]]
provider = "wa-me"
selection = "both"
"#;

/// `wa-me`'s file, with the default quiet of 12 hours.
fn wa_me(home: &std::path::Path) -> akoe_config::Account {
    let layout = Layout::new(home);
    std::fs::create_dir_all(layout.config_dir()).unwrap();
    std::fs::write(layout.main_file(), MAIN).unwrap();
    let name = "wa-me".parse().unwrap();
    std::fs::write(layout.account_file(&name), WA_ME).unwrap();
    let config = Config::load(&layout).unwrap();
    config.account(&name).unwrap().clone()
}

/// Ana's direct stream as one read found it.
fn ana(messages: Vec<ObservedMessage>) -> ObservedConversation {
    conversation(direct(ANA), messages)
}

fn said(id: &str, author: &str, at: &str, words: &str) -> ObservedMessage {
    message(id, author, t(at), words)
}

/// Records `c` as a read that vouches up to `now` does, in one transaction.
fn read(store: &mut Store, account: &akoe_config::Account, c: &ObservedConversation, now: &str) {
    let clock = Ticking(std::sync::Mutex::new(t(now)));
    let owner: Vec<PersonId> = vec![OWNER.parse().unwrap()];
    let how = Recording {
        account,
        owner: &owner,
        words: WordsKept::Record,
        scope: None,
        moment: Moment::vouched_now(t(now)),
    };
    let mut db = LedgerDb::new(store, &clock, AccountSide::default());
    let mut tx = db.begin().unwrap();
    record::conversation(&mut tx, &how, c, t(now)).unwrap();
    tx.commit().unwrap();
}

#[test]
fn a_resolved_task_reported_later_dates_the_close_at_the_quiets_end() {
    // §FS-names.1.5.1: "never when Akoe noticed. Where a resolution's time is unknown, the
    // quiet's end dates it." Ana's task is resolved after the owner's 21:00 answer; Akoe
    // next reads three days later, vouching for all of it, and Ana wrote again at 09:30.
    let dir = tempfile::tempdir().unwrap();
    let account = wa_me(dir.path());
    let mut store = Store::open(&dir.path().join("wa-me").join("store.sqlite")).unwrap();
    let mut task = said(
        "wa.ana.1",
        ANA,
        "2026-12-01T20:00:00Z",
        "Can you check the order?",
    );
    task.task = Some(TaskState::Open);
    let answer = said("wa.me.1", OWNER, "2026-12-01T21:00:00Z", "On it.");
    read(
        &mut store,
        &account,
        &ana(vec![task.clone(), answer.clone()]),
        "2026-12-01T21:30:00Z",
    );
    let resolved = ObservedMessage {
        task: Some(TaskState::Resolved),
        ..task
    };
    let next = said("wa.ana.2", ANA, "2026-12-02T09:30:00Z", "Thanks!");
    let later = ana(vec![resolved, answer, next]);
    read(&mut store, &account, &later, "2026-12-04T21:30:00Z");
    // A read that reports the resolution again changes nothing more.
    read(&mut store, &account, &later, "2026-12-05T21:30:00Z");

    let tx = store.read().unwrap();
    let key = tx
        .find_venue(&akoe_store::ConversationVenue::Stream(ANA.parse().unwrap()))
        .unwrap()
        .unwrap();
    let units = tx.units_of(key).unwrap();
    let seals: Vec<(UnitOrdinal, Option<(Timestamp, SealReason)>)> = units
        .iter()
        .map(|u| (u.ordinal, u.seal.map(|s| (s.at, s.reason))))
        .collect();
    assert_eq!(
        seals,
        [
            (
                UnitOrdinal::FIRST,
                Some((t("2026-12-02T09:00:00Z"), SealReason::Closed))
            ),
            (UnitOrdinal::FIRST.next(), None),
        ],
        "~1 closed when the quiet ended, and Ana's 09:30 opened ~2"
    );
    let second = tx.members(units[1].id).unwrap();
    let ids: Vec<&str> = second.iter().map(|m| m.native_id.as_str()).collect();
    assert_eq!(ids, ["wa.ana.2"]);
}
