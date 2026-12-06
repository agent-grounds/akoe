//! Retirement is a person's act on one unit, and a retired unit comes back
//! only when someone else changes it: an inbound message that joins it, or an
//! inbound edit or deletion of one of its messages, never traffic in another
//! unit of the stream (§FS-record.4.1). A stream's own id names no unit, so
//! `retire` and `purge` refuse it and ask for one of its units
//! (§FS-interfaces.7.1).

use serde_json::json;

use super::fixture::{ANA, ANA_CHAT, OWNER, ana_chat, chat, find, ids, unit, words};
use super::keeper::{Keeper, account};

fn retire(k: &Keeper, n: u32) {
    let row = format!("wa-me:{}", unit(ANA_CHAT, n));
    let (code, _, err) = k.akoe(&["retire", &row]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn a_retired_unit_comes_back_only_when_someone_else_changes_it() {
    // §FS-record.4.1: reactivation is judged per unit, not by the stream's generation.
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    let at = |d: &str, t: &str| format!("2026-12-0{d}T{t}:00Z");
    k.live(
        &ana_chat(),
        chat("a1", ANA, "Ana", &at("1", "08:00"), "The invoice?"),
    );
    k.sync();
    k.until(|a| a.len() == 1);
    retire(&k, 1);
    k.until(|a| a.is_empty());
    // Ana writes in the open episode: her message joins it, and it is back.
    k.live(
        &ana_chat(),
        chat("a2", ANA, "Ana", &at("1", "08:30"), "Hello?"),
    );
    k.sync();
    let back = k.until(|a| a.len() == 1);
    assert_eq!(words(&back[0]), ["The invoice?", "Hello?"]);
    k.live(
        &ana_chat(),
        chat("o1", OWNER, "Owner", &at("1", "09:00"), "Sent."),
    );
    k.sync();
    retire(&k, 1);
    // Her next message opens ~2 after the close; ~1 stays retired.
    k.live(
        &ana_chat(),
        chat("a3", ANA, "Ana", &at("3", "10:00"), "Thanks!"),
    );
    k.sync();
    let answer = k.until(|a| a.len() == 1);
    assert_eq!(ids(&answer), [unit(ANA_CHAT, 2)]);
    // Her deletion of one of ~1's messages brings ~1 back as it stands.
    k.caught_up_to(&at("3", "11:00"));
    k.step(json!({"kind": "deleted", "message": "a2", "at": at("3", "11:00")}));
    k.sync();
    let answer = k.until(|a| a.len() == 2);
    let first = find(&answer, &unit(ANA_CHAT, 1)).unwrap();
    assert_eq!(words(first), ["The invoice?", "(message deleted)", "Sent."]);
    assert_eq!(
        words(find(&answer, &unit(ANA_CHAT, 2)).unwrap()),
        ["Thanks!"]
    );
}

#[test]
fn retire_and_purge_refuse_a_streams_own_id_and_ask_for_one_of_its_units() {
    // §FS-interfaces.7.1: "a stream's own id is refused, and the person is asked to name one
    // of its units, such as `<id>~1`".
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    let at = |d: &str, t: &str| format!("2026-12-0{d}T{t}:00Z");
    k.live(
        &ana_chat(),
        chat("a1", ANA, "Ana", &at("1", "08:00"), "The invoice?"),
    );
    k.live(
        &ana_chat(),
        chat("o1", OWNER, "Owner", &at("1", "09:00"), "Sent."),
    );
    k.live(
        &ana_chat(),
        chat("a2", ANA, "Ana", &at("3", "10:00"), "Thanks!"),
    );
    k.sync();
    let both = [unit(ANA_CHAT, 1), unit(ANA_CHAT, 2)];
    assert_eq!(ids(&k.until(|a| a.len() == 2)), both);
    // §FS-interfaces.4.5: a row key names no account, so `akoe` stands in its place.
    let refusal = format!(
        "refused: {ANA_CHAT} is a whole stream; name one of its units, such as {ANA_CHAT}~1"
    );
    let row = format!("wa-me:{ANA_CHAT}");
    for command in ["retire", "purge"] {
        for (args, who) in [
            (vec![command, row.as_str()], "akoe"),
            (vec![command, "wa-me", ANA_CHAT], "wa-me"),
        ] {
            let (code, _, err) = k.akoe(&args);
            assert_eq!(code, 2, "{args:?}: {err}");
            assert_eq!(err.trim(), format!("{who}: {refusal}"), "{args:?}");
        }
    }
    // Nothing was retired: both units are still reported.
    assert_eq!(ids(&k.messages().unwrap()), both);
}
