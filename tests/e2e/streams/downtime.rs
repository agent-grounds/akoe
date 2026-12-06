//! Downtime: what the network queued for the linked device while `akoed` was
//! down is received on restart, and a message Akoe never vouched the quiet
//! before joins the open episode (§FS-record.3.6, §FS-names.1.5).

use serde_json::json;

use super::fixture::{ANA, ANA_CHAT, OWNER, ana_chat, chat, find, unit, words};
use super::keeper::{Keeper, account};

#[test]
fn a_message_queued_while_akoed_was_down_is_received_and_joins_the_open_episode() {
    // §FS-names.1.5's example: down from 22:00 to 11:00, Ana's 10:30 message joins ~1.
    let mut k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    k.live(
        &ana_chat(),
        chat(
            "a1",
            ANA,
            "Ana",
            "2026-12-01T20:00:00Z",
            "Dinner on Friday?",
        ),
    );
    k.live(
        &ana_chat(),
        chat("o1", OWNER, "Owner", "2026-12-01T21:00:00Z", "Gladly."),
    );
    k.caught_up_to("2026-12-01T22:00:00Z");
    k.sync();
    k.until(|a| a.len() == 1);
    k.restart(|k| {
        let late = chat("a2", ANA, "Ana", "2026-12-02T10:30:00Z", "Shall I book?");
        k.deliver(&ana_chat(), late);
    });
    k.step(json!({"kind": "answer"}));
    k.caught_up_to("2026-12-02T11:00:00Z");
    k.sync();
    let answer = k.until(|a| a.first().is_some_and(|c| words(c).len() == 3));
    assert_eq!(
        answer.len(),
        1,
        "no ~2: Akoe never vouched for the quiet past 22:00"
    );
    let first = find(&answer, &unit(ANA_CHAT, 1)).unwrap();
    assert_eq!(
        words(first),
        ["Dinner on Friday?", "Gladly.", "Shall I book?"]
    );
    assert!(
        first["threads"][0].get("reply").is_some(),
        "~1 is still the newest"
    );
    assert!(
        k.acked().contains(&"a2".to_owned()),
        "acknowledged once committed"
    );
}
