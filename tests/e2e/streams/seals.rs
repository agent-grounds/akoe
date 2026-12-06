//! A change of a room's attention mode or of the declared scope seals a
//! stream's open unit by force, applied with `akoe reload`: the numbering
//! goes on, a sealed unit still waiting on the owner stays reported by the
//! source whose scope now holds the stream, and `none` or no scope takes the
//! stream's units out of the answer (§FS-names.6, §FS-names.6.1).

use serde_json::{Value, json};

use super::fixture::{
    ANA, ANA_CHAT, BO, BO_CHAT, GROUP, OWNER, ana_chat, chat, direct, find, group, ids, mentioning,
    unit, words,
};
use super::keeper::{Keeper, account};

/// The time before which no forced seal of these tests can be dated: each is
/// applied now, long after every message (§FS-names.1.5.1).
const BEFORE_ANY_RELOAD: &str = "2026-12-05T00:00:00Z";

/// The session's answer and its catch-up to `at`: the lease, vouching up to
/// `at` (§FS-record.3.3).
fn lease(k: &Keeper, at: &str) {
    k.step(json!({"kind": "answer"}));
    k.caught_up_to(at);
}

fn at(t: &str) -> String {
    format!("2026-12-01T{t}:00Z")
}

fn seal_of(k: &Keeper, stream: &str, n: usize) -> Value {
    k.thread(stream)["units"][n - 1]["seal"].clone()
}

fn forced(seal: &Value, reason: &str) {
    assert_eq!(seal["reason"], reason, "{seal}");
    let at = seal["at"].as_str().unwrap();
    assert!(at > BEFORE_ANY_RELOAD, "dated when applied: {at}");
}

#[test]
fn switching_a_group_to_addressed_seals_its_episode_still_waiting() {
    // §FS-names.6's example: ~1 seals as `mode`, still waiting; the next mention opens ~2.
    let k = Keeper::start(&account("all", ""));
    lease(&k, &at("09:00"));
    k.live(&group(), chat("g1", BO, "Bo", &at("09:00"), "Hello all"));
    k.live(&group(), chat("g2", OWNER, "Owner", &at("09:05"), "Hi"));
    k.live(
        &group(),
        chat("g3", BO, "Bo", &at("09:10"), "Who brings the projector?"),
    );
    k.sync();
    k.until(|a| a.len() == 1);
    k.reload(&account("addressed", ""));
    lease(&k, &at("09:15"));
    k.live(&group(), chat("g4", BO, "Bo", &at("09:20"), "Anyone?"));
    let mention = chat("g5", BO, "Bo", &at("09:30"), "@owner, can you?");
    k.live(&group(), mentioning(mention, &[OWNER]));
    k.sync();
    let answer = k.until(|a| a.len() == 2);
    assert_eq!(ids(&answer), [unit(GROUP, 1), unit(GROUP, 2)]);
    let first = find(&answer, &unit(GROUP, 1)).unwrap();
    assert_eq!(
        words(first).last().map(String::as_str),
        Some("Who brings the projector?"),
        "still waiting on the owner"
    );
    assert_eq!(
        words(find(&answer, &unit(GROUP, 2)).unwrap()),
        ["@owner, can you?"]
    );
    forced(&seal_of(&k, GROUP, 1), "mode");
    assert_eq!(k.thread(GROUP)["units"][1]["kind"], "exchange");
}

#[test]
fn switching_a_group_back_to_all_seals_its_exchange_still_waiting() {
    // §FS-names.1.6: between `addressed` and `all` the forced seal is no natural close.
    let k = Keeper::start(&account("addressed", ""));
    lease(&k, &at("09:00"));
    let mention = chat("g1", BO, "Bo", &at("09:00"), "@owner, can you?");
    k.live(&group(), mentioning(mention, &[OWNER]));
    k.sync();
    k.until(|a| a.len() == 1);
    k.reload(&account("all", ""));
    lease(&k, &at("09:05"));
    k.live(&group(), chat("g2", BO, "Bo", &at("09:10"), "Anyone?"));
    k.sync();
    let answer = k.until(|a| a.len() == 2);
    assert_eq!(
        words(find(&answer, &unit(GROUP, 1)).unwrap()),
        ["@owner, can you?"]
    );
    assert_eq!(words(find(&answer, &unit(GROUP, 2)).unwrap()), ["Anyone?"]);
    forced(&seal_of(&k, GROUP, 1), "mode");
    assert_eq!(k.thread(GROUP)["units"][1]["kind"], "episode");
}

#[test]
fn none_takes_the_room_out_and_switching_back_reports_its_units_again() {
    // §FS-names.6.1: nothing read while `none` ever joins; the numbering continues.
    let k = Keeper::start(&account("all", ""));
    lease(&k, &at("09:00"));
    k.live(&group(), chat("g1", BO, "Bo", &at("09:00"), "Hello all"));
    k.sync();
    k.until(|a| a.len() == 1);
    k.reload(&account("none", ""));
    lease(&k, &at("09:05"));
    k.live(&group(), chat("g2", BO, "Bo", &at("09:10"), "Anyone?"));
    k.sync();
    assert_eq!(k.until(|a| a.is_empty()), Vec::<Value>::new());
    forced(&seal_of(&k, GROUP, 1), "mode");
    k.reload(&account("all", ""));
    lease(&k, &at("09:15"));
    k.live(&group(), chat("g3", BO, "Bo", &at("09:20"), "Back again"));
    k.sync();
    let answer = k.until(|a| a.len() == 2);
    assert_eq!(
        words(find(&answer, &unit(GROUP, 1)).unwrap()),
        ["Hello all"]
    );
    assert_eq!(
        words(find(&answer, &unit(GROUP, 2)).unwrap()),
        ["Back again"]
    );
}

/// `wa-me` split: Ana's chat named by scope `named` when `named` is Ana's,
/// every other direct chat caught by scope `direct`.
fn split(named: &str) -> String {
    format!(
        "network = \"whatsapp\"\nidentity = \"+15550100\"\n\n\
         [[scope]]\nprovider = \"wa-me-named\"\nname = \"named\"\nselection = \"named\"\n\
         direct = [\"{named}\"]\n\n\
         [[scope]]\nprovider = \"wa-me-direct\"\nname = \"direct\"\nselection = \"direct\"\n\
         excluded = [\"15550199@s.whatsapp.net\"]\n"
    )
}

#[test]
fn a_chat_that_moves_scope_seals_and_stays_reported_by_the_scope_now_holding_it() {
    // §FS-names.6: sealed as `scope`, still waiting, answered by the source that now holds it.
    let k = Keeper::start(&split(ANA_CHAT));
    lease(&k, &at("09:00"));
    k.live(
        &ana_chat(),
        chat("a1", ANA, "Ana", &at("09:00"), "Can you call me?"),
    );
    k.sync();
    let named = k.messages_of("wa-me-named", "named").unwrap();
    assert_eq!(ids(&named), [unit(ANA_CHAT, 1)]);
    k.reload(&split(BO_CHAT));
    lease(&k, &at("09:01"));
    k.live(&direct(BO_CHAT), chat("b1", BO, "Bo", &at("09:05"), "Hi"));
    k.sync();
    k.messages_of("wa-me-direct", "direct").unwrap();
    forced(&seal_of(&k, ANA_CHAT, 1), "scope");
    let now = k.messages_of("wa-me-direct", "direct").unwrap();
    assert_eq!(
        ids(&now),
        [unit(ANA_CHAT, 1)],
        "the scope now holding it reports it"
    );
    assert_eq!(words(&now[0]), ["Can you call me?"]);
    let named = k.messages_of("wa-me-named", "named").unwrap();
    assert_eq!(ids(&named), [unit(BO_CHAT, 1)]);
    k.live(&ana_chat(), chat("a2", ANA, "Ana", &at("09:10"), "Hello?"));
    k.sync();
    let now = k.messages_of("wa-me-direct", "direct").unwrap();
    assert_eq!(ids(&now), [unit(ANA_CHAT, 1), unit(ANA_CHAT, 2)]);
}

#[test]
fn a_chat_that_leaves_every_scope_leaves_the_answer() {
    // §FS-names.6, §FS-names.6.1: excluded, its units leave, sealed as `scope`.
    let k = Keeper::start(&account("all", ""));
    lease(&k, &at("09:00"));
    k.live(
        &ana_chat(),
        chat("a1", ANA, "Ana", &at("09:00"), "Can you call me?"),
    );
    k.sync();
    k.until(|a| a.len() == 1);
    let excluded = account("all", "").replace(
        "excluded = [\"15550199@s.whatsapp.net\"]",
        &format!("excluded = [\"15550199@s.whatsapp.net\", \"{ANA_CHAT}\"]"),
    );
    k.reload(&excluded);
    lease(&k, &at("09:05"));
    k.sync();
    assert_eq!(k.until(|a| a.is_empty()), Vec::<Value>::new());
    forced(&seal_of(&k, ANA_CHAT, 1), "scope");
}
