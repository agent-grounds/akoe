//! A group read `addressed`, cut into exchanges as a live keeper records it:
//! §FS-names.1.6's example, its variations, and every case that must select
//! nothing (§FS-names.1.6, §FS-names.1.6.1).

use serde_json::{Value, json};

use super::fixture::{
    BO, CY, GROUP, OWNER, OWNER_TOO, chat, find, group, ids, mentioning, referring, unit, words,
};
use super::keeper::{Keeper, account};

/// `akoed` keeping the group read `addressed`, the lease held.
fn addressed() -> Keeper {
    let k = Keeper::start(&account("addressed", ""));
    k.step(json!({"kind": "answer"}));
    k
}

/// `m` arriving live in the group.
fn say(k: &Keeper, m: Value) {
    k.live(&group(), m);
}

fn bo(id: &str, at: &str, w: &str) -> Value {
    chat(id, BO, "Bo", &format!("2026-12-01T{at}:00Z"), w)
}

fn cy(id: &str, at: &str, w: &str) -> Value {
    chat(id, CY, "Cy", &format!("2026-12-01T{at}:00Z"), w)
}

fn owner(id: &str, at: &str, w: &str) -> Value {
    chat(id, OWNER, "Owner", &format!("2026-12-01T{at}:00Z"), w)
}

/// The answer once the session caught up to now.
fn settled(k: &Keeper, units: usize) -> Vec<Value> {
    k.step(json!({"kind": "catch-up"}));
    k.sync();
    k.until(|a| a.len() == units)
}

#[test]
fn the_exchange_holds_bo_cy_and_the_answer_and_seals_while_the_room_talks() {
    // §FS-names.1.6's example: the football after 10:20 joins nothing; the seal is at 22:20.
    let k = addressed();
    say(
        &k,
        mentioning(
            bo("g1", "10:02", "@owner, can you bring the projector?"),
            &[OWNER],
        ),
    );
    say(&k, cy("g2", "10:03", "I have the projector"));
    say(&k, owner("g3", "10:20", "Yes, I will bring it."));
    say(&k, bo("g4", "10:25", "Did you see the match?"));
    say(&k, cy("g5", "10:30", "What a goal"));
    say(&k, bo("g6", "21:00", "Replay tonight"));
    say(&k, cy("g7", "23:00", "Rematch on Sunday"));
    let answer = settled(&k, 1);
    let first = find(&answer, &unit(GROUP, 1)).unwrap();
    assert_eq!(
        words(first),
        [
            "@owner, can you bring the projector?",
            "I have the projector",
            "Yes, I will bring it."
        ]
    );
    assert_eq!(
        first["title"],
        "Family: @owner, can you bring the projector?"
    );
    assert_eq!(first["room"], "whatsapp:120363000000000011@g.us");
    assert_eq!(first["reasons"], json!(["mentioned", "in-thread"]));
    let thread = k.thread(GROUP);
    assert_eq!(
        thread["units"][0]["seal"],
        json!({"at": "2026-12-01T22:20:00Z", "reason": "closed"})
    );
    assert_eq!(thread["units"][0]["kind"], "exchange");
}

#[test]
fn a_second_mention_joins_and_a_second_answer_brings_in_the_room_since_the_first() {
    // §FS-names.1.6's example: a mention before 10:20 joins; the 10:40 answer brings the football.
    let k = addressed();
    say(
        &k,
        mentioning(
            bo("g1", "10:02", "@owner, can you bring the projector?"),
            &[OWNER],
        ),
    );
    say(&k, cy("g2", "10:03", "I have the projector"));
    say(
        &k,
        mentioning(bo("g3", "10:10", "@owner, and the cable?"), &[OWNER]),
    );
    say(&k, owner("g4", "10:20", "Yes, both."));
    say(&k, referring(bo("g5", "10:22", "Thanks!"), "g4", OWNER));
    say(&k, bo("g6", "10:25", "Did you see the match?"));
    say(&k, cy("g7", "10:30", "What a goal"));
    say(&k, owner("g8", "10:40", "I missed it."));
    say(&k, cy("g9", "10:45", "Shame"));
    let answer = settled(&k, 1);
    assert_eq!(
        words(find(&answer, &unit(GROUP, 1)).unwrap()),
        [
            "@owner, can you bring the projector?",
            "I have the projector",
            "@owner, and the cable?",
            "Yes, both.",
            "Thanks!",
            "Did you see the match?",
            "What a goal",
            "I missed it."
        ]
    );
}

#[test]
fn nothing_that_does_not_address_the_owner_natively_selects_anything() {
    // §FS-names.1.6, §FS-names.1.6.1: matters ruling V-D02's cases each select nothing.
    let k = addressed();
    say(
        &k,
        bo("g1", "09:00", "Is the owner coming? +15550100 said so"),
    );
    say(&k, referring(bo("g2", "09:01", "As I said"), "g1", BO));
    say(
        &k,
        mentioning(bo("g3", "09:02", "@Cy, are you coming?"), &[CY]),
    );
    say(&k, referring(cy("g4", "09:03", "On my way"), "g3", BO));
    say(&k, cy("g5", "09:04", "Traffic is bad"));
    say(&k, bo("g6", "09:05", "Same here"));
    say(
        &k,
        mentioning(owner("g7", "09:06", "@me, note to self"), &[OWNER_TOO]),
    );
    say(
        &k,
        referring(owner("g8", "09:07", "Quoting myself"), "g7", OWNER),
    );
    k.step(json!({"kind": "catch-up"}));
    k.sync();
    assert_eq!(k.messages().unwrap(), Vec::<Value>::new(), "no unit");
    // Then Bo addresses the owner: only that message opens ~1, and the owner's
    // answer in it brings in nothing recorded before it opened.
    say(
        &k,
        mentioning(
            bo("g9", "10:02", "@owner, can you bring the projector?"),
            &[OWNER],
        ),
    );
    say(&k, owner("g10", "10:20", "Yes."));
    let answer = settled(&k, 1);
    assert_eq!(
        words(find(&answer, &unit(GROUP, 1)).unwrap()),
        ["@owner, can you bring the projector?", "Yes."]
    );
}

#[test]
fn after_the_owner_s_last_answer_only_native_addressing_joins_before_the_seal() {
    // §FS-names.1.6, the room proof's cases c to f: none of them joins; the seal holds none.
    let k = addressed();
    say(
        &k,
        mentioning(
            bo("g1", "10:02", "@owner, can you bring the projector?"),
            &[OWNER],
        ),
    );
    say(&k, owner("g2", "10:20", "Yes."));
    say(
        &k,
        referring(bo("g3", "10:21", "Note my earlier point"), "g1", BO),
    );
    say(
        &k,
        mentioning(bo("g4", "10:22", "@Cy, are you coming?"), &[CY]),
    );
    say(&k, referring(cy("g5", "10:23", "On my way"), "g4", BO));
    say(&k, bo("g6", "10:24", "Traffic?"));
    say(&k, cy("g7", "10:25", "Bad"));
    let answer = settled(&k, 1);
    assert_eq!(
        words(find(&answer, &unit(GROUP, 1)).unwrap()),
        ["@owner, can you bring the projector?", "Yes."]
    );
    let thread = k.thread(GROUP);
    assert_eq!(thread["units"][0]["seal"]["at"], "2026-12-01T22:20:00Z");
    assert_eq!(thread["units"][0]["messages"].as_array().unwrap().len(), 2);
}

#[test]
fn traffic_between_a_seal_and_the_next_opening_never_joins_the_next_exchange() {
    // §FS-names.1.6: one exchange open per room; the numbering goes on; nothing reaches back.
    let k = addressed();
    say(
        &k,
        mentioning(bo("g1", "08:00", "@owner, lunch?"), &[OWNER]),
    );
    say(&k, owner("g2", "08:05", "Yes."));
    say(&k, cy("g3", "20:06", "Anyone up?"));
    say(&k, bo("g4", "20:07", "Me"));
    // Addressing either of the owner's identities opens it (§FS-names.4.2).
    say(
        &k,
        mentioning(cy("g5", "20:10", "@owner, the keys?"), &[OWNER_TOO]),
    );
    say(
        &k,
        mentioning(bo("g6", "20:11", "@owner, and the projector?"), &[OWNER]),
    );
    say(&k, bo("g7", "20:12", "Also the cable"));
    say(&k, owner("g8", "20:15", "Both on the shelf."));
    let answer = settled(&k, 2);
    assert_eq!(ids(&answer), [unit(GROUP, 1), unit(GROUP, 2)]);
    assert_eq!(
        words(find(&answer, &unit(GROUP, 2)).unwrap()),
        [
            "@owner, the keys?",
            "@owner, and the projector?",
            "Also the cable",
            "Both on the shelf."
        ]
    );
    let live: Vec<bool> = answer
        .iter()
        .map(|c| c["threads"][0].get("reply").is_some())
        .collect();
    assert_eq!(live, [false, true], "only the newest unit is live");
}

#[test]
fn an_exchange_answered_by_a_late_reaction_seals_a_quiet_period_after_it() {
    // §FS-names.1.6: quiet runs from the later of the last member and the owner's reaction on it.
    let k = addressed();
    say(
        &k,
        mentioning(bo("g1", "08:00", "@owner, ready?"), &[OWNER]),
    );
    k.caught_up_to("2026-12-01T09:00:00Z");
    k.step(
        json!({"kind": "reaction", "author": OWNER, "on": "g1", "emoji": "👍",
        "added": true, "at": "2026-12-01T09:00:00Z"}),
    );
    say(
        &k,
        mentioning(bo("g2", "20:30", "@owner, still?"), &[OWNER]),
    );
    let answer = settled(&k, 1);
    assert_eq!(
        words(find(&answer, &unit(GROUP, 1)).unwrap()),
        ["@owner, ready?", "@owner, still?"],
        "20:30 is within the quiet after the 09:00 reaction"
    );
}
