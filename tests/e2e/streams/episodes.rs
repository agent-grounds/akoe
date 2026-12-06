//! Ana's direct chat cut into episodes as a live keeper records it: each
//! message arrives with the session caught up to its time, so Akoe vouches
//! for quiet exactly as far as it lived through it (§FS-names.1.5,
//! §FS-names.1.5.1).

use serde_json::{Value, json};

use super::fixture::{
    ANA, ANA_CHAT, BO, BO_CHAT, OWNER, ana_chat, chat, direct, find, ids, unit, words,
};
use super::keeper::{Keeper, account};

/// Ana's chat through three episodes, the third answered by the owner at
/// 21:00: §FS-names.1.5's example, each message arriving live.
fn three_episodes() -> Keeper {
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    let ana = |k: &Keeper, id: &str, at: &str, w: &str| {
        k.caught_up_to(at);
        k.deliver(&ana_chat(), chat(id, ANA, "Ana", at, w));
    };
    let owner = |k: &Keeper, id: &str, at: &str, w: &str| {
        k.caught_up_to(at);
        k.own(&ana_chat(), chat(id, OWNER, "Owner", at, w));
    };
    ana(&k, "a1", "2026-12-01T08:00:00Z", "Lunch on Tuesday?");
    owner(&k, "o1", "2026-12-01T09:00:00Z", "Yes, 12:30.");
    ana(&k, "a2", "2026-12-02T08:00:00Z", "Which place?");
    owner(&k, "o2", "2026-12-02T08:30:00Z", "The usual.");
    ana(
        &k,
        "a3",
        "2026-12-03T10:00:00Z",
        "Can you check the delivery date?",
    );
    owner(&k, "o3", "2026-12-03T21:00:00Z", "I will check tomorrow.");
    k
}

/// Ana writes at `at` the morning after the owner's 21:00 answer, arriving
/// live; the answer once the session caught up to now.
fn ana_writes_at(at: &str) -> Vec<Value> {
    let k = three_episodes();
    k.caught_up_to(at);
    k.deliver(&ana_chat(), chat("a4", ANA, "Ana", at, "Any news?"));
    k.step(json!({"kind": "catch-up"}));
    k.sync();
    k.until(|a| a.iter().any(|c| words(c).contains(&"Any news?".to_owned())))
}

#[test]
fn ana_s_next_message_joins_3_at_0859_and_opens_4_from_0900() {
    // §FS-names.1.5: the episode closes 12 hours after the owner's last word.
    let joined = ana_writes_at("2026-12-04T08:59:00Z");
    assert_eq!(
        ids(&joined),
        [unit(ANA_CHAT, 1), unit(ANA_CHAT, 2), unit(ANA_CHAT, 3)]
    );
    let third = find(&joined, &unit(ANA_CHAT, 3)).unwrap();
    assert_eq!(
        words(third),
        [
            "Can you check the delivery date?",
            "I will check tomorrow.",
            "Any news?"
        ]
    );
    // §FS-interfaces.3.4.1: answered from the record alone, a keeper's unit has no url.
    assert!(joined.iter().all(|u| u.get("url").is_none()), "{joined:#?}");
    // §FS-names.1.5.1: the quiet has passed at its end exactly.
    for at in ["2026-12-04T09:00:00Z", "2026-12-04T09:01:00Z"] {
        let opened = ana_writes_at(at);
        assert_eq!(
            ids(&opened),
            [
                unit(ANA_CHAT, 1),
                unit(ANA_CHAT, 2),
                unit(ANA_CHAT, 3),
                unit(ANA_CHAT, 4)
            ],
            "{at}"
        );
        let fourth = find(&opened, &unit(ANA_CHAT, 4)).unwrap();
        assert_eq!(words(fourth), ["Any news?"], "nothing carried in");
        let third = find(&opened, &unit(ANA_CHAT, 3)).unwrap();
        assert_eq!(words(third).len(), 2, "~3 stays reported, closed");
    }
}

#[test]
fn a_close_is_dated_when_the_quiet_ended_and_only_the_newest_unit_is_live() {
    // §FS-names.1.5.1: Akoe looks three days later; ~3 sealed at 09:00, and 09:00 opens ~4.
    let k = three_episodes();
    k.step(json!({"kind": "catch-up"}));
    k.sync();
    let thread = k.thread(&unit(ANA_CHAT, 3));
    let third = &thread["units"][2];
    assert_eq!(third["id"], unit(ANA_CHAT, 3));
    assert_eq!(
        third["seal"],
        json!({"at": "2026-12-04T09:00:00Z", "reason": "closed"})
    );
    let at = "2026-12-04T09:00:00Z";
    k.deliver(
        &ana_chat(),
        chat("a4", ANA, "Ana", at, "So, did you check?"),
    );
    let answer = k.until(|a| a.len() == 4);
    let fourth = find(&answer, &unit(ANA_CHAT, 4)).unwrap();
    assert_eq!(words(fourth), ["So, did you check?"]);
    assert_eq!(fourth["title"], "Ana: So, did you check?");
    // §FS-names.1.5: only the newest unit carries a live descriptor; the rest are copy-only.
    let live: Vec<bool> = answer
        .iter()
        .map(|c| c["threads"][0].get("reply").is_some())
        .collect();
    assert_eq!(live, [false, false, false, true]);
    let titles: Vec<&str> = answer
        .iter()
        .map(|c| c["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "Ana: Lunch on Tuesday?",
            "Ana: Which place?",
            "Ana: Can you check the delivery date?",
            "Ana: So, did you check?"
        ]
    );
}

#[test]
fn a_late_message_joins_the_open_episode_until_its_seal_is_recorded() {
    // §FS-names.1.5.1: a seal once recorded takes no member, and no membership is revised.
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    let bo = direct(BO_CHAT);
    k.caught_up_to("2026-12-01T20:00:00Z");
    k.deliver(
        &ana_chat(),
        chat("a1", ANA, "Ana", "2026-12-01T20:00:00Z", "Dinner?"),
    );
    k.deliver(&bo, chat("b1", BO, "Bo", "2026-12-01T20:00:00Z", "Cinema?"));
    k.caught_up_to("2026-12-01T21:00:00Z");
    k.own(
        &ana_chat(),
        chat("o1", OWNER, "Owner", "2026-12-01T21:00:00Z", "Sure."),
    );
    k.own(
        &bo,
        chat("o2", OWNER, "Owner", "2026-12-01T21:00:00Z", "Sure."),
    );
    // Sent within the quiet, delivered at 08:00 next morning: Ana's joins ~1.
    k.caught_up_to("2026-12-02T08:00:00Z");
    let late = "2026-12-01T22:00:00Z";
    k.deliver(&ana_chat(), chat("a2", ANA, "Ana", late, "Eight o'clock?"));
    // Akoe vouches past 09:00, so Bo's ~1 seals; his late message opens ~2.
    k.caught_up_to("2026-12-02T10:00:00Z");
    k.deliver(&bo, chat("b2", BO, "Bo", late, "Eight o'clock?"));
    k.step(json!({"kind": "catch-up"}));
    k.sync();
    let answer = k.until(|a| a.len() == 3);
    let ana = find(&answer, &unit(ANA_CHAT, 1)).unwrap();
    assert_eq!(words(ana), ["Dinner?", "Sure.", "Eight o'clock?"]);
    assert!(find(&answer, &unit(ANA_CHAT, 2)).is_none());
    let bo1 = find(&answer, &unit(BO_CHAT, 1)).unwrap();
    assert_eq!(words(bo1), ["Cinema?", "Sure."], "never revised");
    let bo2 = find(&answer, &unit(BO_CHAT, 2)).unwrap();
    assert_eq!(words(bo2), ["Eight o'clock?"]);
    let thread = k.thread(BO_CHAT);
    assert_eq!(
        thread["units"][0]["seal"],
        json!({"at": "2026-12-02T09:00:00Z", "reason": "closed"})
    );
    assert!(k.thread(ANA_CHAT)["units"][0]["seal"].is_null());
}

#[test]
fn the_owner_s_reaction_as_it_stands_is_the_last_word() {
    // §FS-names.1.5, §FS-names.1.5.1: a reaction on the last message permits a close; removed, not.
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    let bo = direct(BO_CHAT);
    let react = |on: &str, added: bool, at: &str| {
        json!({"kind": "reaction", "author": OWNER, "on": on, "emoji": "👍",
            "added": added, "at": at})
    };
    k.caught_up_to("2026-12-01T08:00:00Z");
    k.deliver(
        &ana_chat(),
        chat("a1", ANA, "Ana", "2026-12-01T08:00:00Z", "Shall I book?"),
    );
    k.deliver(
        &bo,
        chat("b1", BO, "Bo", "2026-12-01T08:00:00Z", "Shall I book?"),
    );
    k.caught_up_to("2026-12-01T08:05:00Z");
    k.step(react("a1", true, "2026-12-01T08:05:00Z"));
    k.step(react("b1", true, "2026-12-01T08:05:00Z"));
    k.caught_up_to("2026-12-01T08:06:00Z");
    k.step(react("b1", false, "2026-12-01T08:06:00Z"));
    // The quiet runs from the reaction: it has passed at 20:05.
    let at = "2026-12-01T20:06:00Z";
    k.caught_up_to(at);
    k.deliver(&ana_chat(), chat("a2", ANA, "Ana", at, "Booked."));
    k.deliver(&bo, chat("b2", BO, "Bo", at, "Booked."));
    k.sync();
    let answer = k.until(|a| a.len() == 3);
    assert_eq!(
        ids(&answer),
        [unit(ANA_CHAT, 1), unit(ANA_CHAT, 2), unit(BO_CHAT, 1)]
    );
    assert_eq!(words(find(&answer, &unit(BO_CHAT, 1)).unwrap()).len(), 2);
    let sealed = &k.thread(ANA_CHAT)["units"][0]["seal"];
    assert_eq!(sealed["at"], "2026-12-01T20:05:00Z");
}

#[test]
fn the_first_message_after_a_close_opens_the_next_episode_whoever_writes_it() {
    // §FS-names.1.5: the owner's own message after a close opens the next episode.
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    k.caught_up_to("2026-12-01T08:00:00Z");
    k.deliver(
        &ana_chat(),
        chat("a1", ANA, "Ana", "2026-12-01T08:00:00Z", "Thanks!"),
    );
    k.caught_up_to("2026-12-01T09:00:00Z");
    k.own(
        &ana_chat(),
        chat("o1", OWNER, "Owner", "2026-12-01T09:00:00Z", "Any time."),
    );
    let at = "2026-12-03T09:00:00Z";
    k.caught_up_to(at);
    k.own(
        &ana_chat(),
        chat("o2", OWNER, "Owner", at, "Are you free Sunday?"),
    );
    k.sync();
    let answer = k.until(|a| a.len() == 2);
    let second = find(&answer, &unit(ANA_CHAT, 2)).unwrap();
    assert_eq!(words(second), ["Are you free Sunday?"]);
    assert_eq!(second["threads"][0]["messages"][0]["mine"], true);
    assert_eq!(second["title"], "Ana: Are you free Sunday?");
}
