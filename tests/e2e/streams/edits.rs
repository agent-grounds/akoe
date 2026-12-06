//! Edits are revisions shown in place, deletions are tombstones, each moves
//! the stream's generation so a draft made before it is refused naming it;
//! a late change stays in its own unit and brings it back from retirement
//! when someone else made it (§FS-record.6.2, §FS-record.6.4,
//! §FS-record.4.1).

use serde_json::{Value, json};

use super::fixture::{ANA, ANA_CHAT, OWNER, ana_chat, chat, find, ids, unit, words};
use super::keeper::{Keeper, account};

fn edit(k: &Keeper, message: &str, words: &str, at: &str) {
    k.caught_up_to(at);
    k.step(json!({"kind": "edited", "message": message, "words": words, "at": at}));
}

fn delete(k: &Keeper, message: &str, text: Option<&str>, at: &str) {
    k.caught_up_to(at);
    k.step(json!({"kind": "deleted", "message": message, "at": at, "deletion_text": text}));
}

fn message(c: &Value, n: usize) -> &Value {
    &c["threads"][0]["messages"][n]
}

/// The live unit's descriptor: a draft prepared on it.
fn draft_on(answer: &[Value], id: &str) -> Value {
    find(answer, id).unwrap()["threads"][0]["reply"].clone()
}

#[test]
fn an_edit_is_shown_in_place_and_a_deletion_shows_no_words_or_files() {
    // §FS-record.6.2's example: €100 edited to €1,000; a draft on revision 1 is stale.
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    let offer = chat(
        "a1",
        ANA,
        "Ana",
        "2026-12-01T08:00:00.250Z",
        "€100 for the lot?",
    );
    k.live(&ana_chat(), offer);
    let mut photo = chat("a2", ANA, "Ana", "2026-12-01T08:01:00Z", "The lot");
    photo["attachments"] = json!({"kind": "known", "files": [{"name": "lot.jpg"}]});
    k.live(&ana_chat(), photo);
    k.live(
        &ana_chat(),
        chat("a3", ANA, "Ana", "2026-12-01T08:02:00Z", "Or best offer"),
    );
    k.sync();
    let before = k.until(|a| a.len() == 1);
    let draft = draft_on(&before, &unit(ANA_CHAT, 1));
    edit(&k, "a1", "€1,000 for the lot?", "2026-12-01T08:05:00Z");
    delete(
        &k,
        "a2",
        Some("This message was deleted"),
        "2026-12-01T08:06:00Z",
    );
    delete(&k, "a3", None, "2026-12-01T08:07:00Z");
    k.sync();
    let answer = k.until(|a| a.len() == 1);
    let c = &answer[0];
    let m = message(c, 0);
    assert_eq!(m["text"], "€1,000 for the lot?", "no marker");
    assert_eq!(
        m["when"], "2026-12-01T08:00:00.25Z",
        "first time, full precision"
    );
    assert_eq!((&m["revision"], &m["edited"]), (&json!(2), &json!(true)));
    assert_eq!((&m["author"], &m["mine"]), (&json!(ANA), &json!(false)));
    assert_eq!(c["title"], "Ana: €1,000 for the lot?");
    let gone = message(c, 1);
    assert_eq!(
        gone["text"], "This message was deleted",
        "the network's own text"
    );
    assert_eq!(
        (&gone["deleted"], &gone["attachments"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(message(c, 2)["text"], "(message deleted)");
    assert!(!c.to_string().contains("lot.jpg") && !c.to_string().contains("best offer"));
    let (code, refused) = k.reply(&draft, "Deal.");
    assert_eq!(code, 0, "a definite refusal is an answer");
    let named = "+15550142 edited a message in ~1: \"€1,000 for the lot?\"";
    let note = format!("wa-me: stale: {named}; nothing sent");
    assert_eq!(refused, json!({"status": "refused", "note": note}));
    assert_eq!(
        k.fake.submissions().unwrap(),
        0,
        "nothing reached the network"
    );
}

#[test]
fn a_late_edit_brings_back_its_retired_unit_and_refuses_a_draft_in_the_next() {
    // §FS-record.6.4's example, and §FS-record.4.1: only someone else's change brings it back.
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    k.live(
        &ana_chat(),
        chat(
            "a1",
            ANA,
            "Ana",
            "2026-12-01T08:00:00Z",
            "€100 for the lot?",
        ),
    );
    k.live(
        &ana_chat(),
        chat(
            "o1",
            OWNER,
            "Owner",
            "2026-12-01T09:00:00Z",
            "Let me think.",
        ),
    );
    let next = chat(
        "a2",
        ANA,
        "Ana",
        "2026-12-03T10:00:00Z",
        "Still interested?",
    );
    k.live(&ana_chat(), next);
    k.sync();
    k.until(|a| a.len() == 2);
    let row = format!("wa-me:{}", unit(ANA_CHAT, 1));
    let (code, _, err) = k.akoe(&["retire", &row]);
    assert_eq!(code, 0, "{err}");
    k.until(|a| ids(a) == [unit(ANA_CHAT, 2)]);
    // The owner's own edit in ~1 is not inbound: ~1 stays retired.
    edit(&k, "o1", "Let me think about it.", "2026-12-04T09:00:00Z");
    k.sync();
    let answer = k.until(|a| ids(a) == [unit(ANA_CHAT, 2)]);
    let draft = draft_on(&answer, &unit(ANA_CHAT, 2));
    // Weeks later Ana edits her offer in ~1, then writes in ~2.
    edit(&k, "a1", "€1,000 for the lot?", "2026-12-20T09:00:00Z");
    let lunch = chat("a3", ANA, "Ana", "2026-12-20T09:05:00Z", "Lunch at 1?");
    k.live(&ana_chat(), lunch);
    k.sync();
    let answer = k.until(|a| a.len() == 2);
    let back = find(&answer, &unit(ANA_CHAT, 1)).unwrap();
    assert_eq!(
        words(back),
        ["€1,000 for the lot?", "Let me think about it."]
    );
    assert_eq!(back["updated_at"], "2026-12-20T09:00:00Z");
    assert_eq!(
        words(find(&answer, &unit(ANA_CHAT, 2)).unwrap()),
        ["Still interested?", "Lunch at 1?"]
    );
    // §FS-sending.5.3's example: the refusal names the edit in ~1, not the lunch message.
    let (code, refused) = k.reply(&draft, "Yes, still.");
    assert_eq!((code, refused["status"].as_str()), (0, Some("refused")));
    assert_eq!(
        refused["note"],
        "wa-me: stale: +15550142 edited a message in ~1: \"€1,000 for the lot?\"; nothing sent"
    );
    assert_eq!(k.fake.submissions().unwrap(), 0);
    // §FS-privacy.2.3: the log names the refusal and carries no words.
    let log = k.d.log();
    assert!(log.contains("refused=stale"), "{log}");
    for words in [
        "€100",
        "€1,000",
        "for the lot",
        "Lunch at 1",
        "Yes, still",
        "Still interested",
    ] {
        assert!(!log.contains(words), "the log carries {words:?}");
    }
}

#[test]
fn a_deleted_last_word_of_the_owner_s_is_still_the_last_word() {
    // §FS-names.1.5.1: an edit or a deletion changes no membership and closes nothing.
    let k = Keeper::start(&account("all", ""));
    k.step(json!({"kind": "answer"}));
    k.live(
        &ana_chat(),
        chat("a1", ANA, "Ana", "2026-12-01T20:00:00Z", "Still on?"),
    );
    k.live(
        &ana_chat(),
        chat("o1", OWNER, "Owner", "2026-12-01T21:00:00Z", "Yes."),
    );
    delete(&k, "o1", None, "2026-12-01T21:30:00Z");
    edit(&k, "a1", "Still on for Friday?", "2026-12-02T08:00:00Z");
    let at = "2026-12-02T09:00:00Z";
    k.live(&ana_chat(), chat("a2", ANA, "Ana", at, "Great."));
    k.sync();
    let answer = k.until(|a| a.len() == 2);
    let first = find(&answer, &unit(ANA_CHAT, 1)).unwrap();
    assert_eq!(words(first), ["Still on for Friday?", "(message deleted)"]);
    let seal = &k.thread(ANA_CHAT)["units"][0]["seal"];
    assert_eq!(
        seal["at"], "2026-12-02T09:00:00Z",
        "the quiet ran from 21:00"
    );
}
