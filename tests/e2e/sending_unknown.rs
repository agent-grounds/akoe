//! §FS-sending.3 end to end: an `unknown` blocks its thread until a person
//! resolves it with `akoe resolve`, its exact replay answers `unknown`, even
//! after a merge with a row whose same words were accepted (§FS-sending.5.1),
//! a read-back with its Message-ID is shown as evidence and resolves nothing,
//! and `akoe:attention` asks for the person meanwhile.

use serde_json::{Value, json};

use crate::sending::{THREAD, World, owners, supplier, supplier_thread};

/// The operations `akoe:attention` lists, by number.
fn listed(w: &World) -> Vec<u64> {
    let envelope = w.attention();
    let Some(matter) = envelope["matters"].as_array().and_then(|m| m.first()) else {
        return vec![];
    };
    let items = matter["data"]["items"].as_array().unwrap();
    items
        .iter()
        .filter_map(|i| i["operation"].as_u64())
        .collect()
}

/// Operation 1, "See you Monday", ends `unknown` on the supplier thread at
/// generation 3; the descriptor ephor saved.
fn unknown_monday(w: &World) -> Value {
    supplier_thread(w);
    let saved = w.target("k1");
    assert_eq!(saved["generation"], 3);
    w.script(json!({"do": "fault", "point": "silence"}));
    let answer = w.reply(&saved, "See you Monday");
    assert_eq!(answer["status"], "unknown", "{answer}");
    saved
}

#[test]
fn an_unknown_blocks_its_thread_and_its_sent_copy_is_only_evidence() {
    // §FS-sending.3's first example: blocked, replay unknown, the Sent copy shown beside it.
    let w = World::new();
    let saved = unknown_monday(&w);
    let blocked = json!({"status": "refused", "note":
        "mail-me: blocked: operation 1 may have been accepted; nothing sent"});
    assert_eq!(w.reply(&saved, "Sorry, wrong date"), blocked);
    let replay = w.reply(&saved, "See you Monday");
    assert_eq!(replay["status"], "unknown");
    // A message with operation 1's Message-ID later appears in Sent.
    let (_, op) = w.operation(&["1"]);
    let own = op["native_id"].as_str().unwrap().to_owned();
    let ids = [THREAD[0], THREAD[1], THREAD[2], own.as_str()];
    w.deliver(
        &ids,
        vec![owners(&own, "2026-10-07T12:00:00Z", "See you Monday")],
    );
    let (code, op) = w.operation(&["1"]);
    assert!(op.get("evidence").is_none(), "nothing read back yet: {op}");
    let current = w.target("k1");
    let (code_after, op) = w.operation(&["1"]);
    assert_eq!((code, code_after), (6, 6), "correlation is not resolution");
    assert_eq!(
        (&op["outcome"], &op["evidence"]),
        (&json!("unknown"), &json!([own]))
    );
    assert_eq!(w.reply(&current, "Sorry, wrong date"), blocked);
    assert_eq!(listed(&w), [1], "attention asks for the person");
    assert_eq!(w.submissions(), 1);
}

#[test]
fn resolved_sent_the_thread_moves_on_and_admits_replies_again() {
    // §FS-sending.3's second example: `akoe resolve mail-me 1 sent`.
    let w = World::new();
    let saved = unknown_monday(&w);
    let envelope = w.attention();
    assert_eq!(envelope["needs_response"], true, "{envelope}");
    let item = &envelope["matters"][0]["data"]["items"][0];
    let resolve = "sudo -u akoe akoe resolve mail-me 1 sent|not-sent";
    assert_eq!(item["resolve"], resolve, "{item}");
    assert_eq!(w.resolve(1, "sent"), 0);
    let (code, op) = w.operation(&["1"]);
    assert_eq!(code, 0, "a person found it sent: {op}");
    assert_eq!(
        (&op["outcome"], &op["finding"]),
        (&json!("unknown"), &json!("sent"))
    );
    assert!(listed(&w).is_empty(), "no longer listed");
    // The replay is success now, and the finding moved the generation.
    assert_eq!(
        w.reply(&saved, "See you Monday"),
        json!({"status": "accepted"})
    );
    let next = w.target("k1");
    assert_eq!(next["generation"], 4, "{next}");
    let stale = json!({"status": "refused", "note":
        "mail-me: stale: operation 1 was found sent; nothing sent"});
    assert_eq!(w.reply(&saved, "And bring the invoice."), stale);
    let accepted = w.reply(&next, "And bring the invoice.");
    assert_eq!(accepted, json!({"status": "accepted"}));
    assert_eq!(w.submissions(), 2);
}

#[test]
fn resolved_not_sent_frees_the_generation_and_the_words_go_as_a_new_operation() {
    // §FS-sending.3: `not-sent` does not advance it; the same words again are new.
    let w = World::new();
    let saved = unknown_monday(&w);
    assert_eq!(w.resolve(1, "not-sent"), 0);
    let (code, op) = w.operation(&["1"]);
    assert_eq!((code, &op["finding"]), (3, &json!("not-sent")), "{op}");
    assert_eq!(w.target("k1")["generation"], 3);
    assert_eq!(
        w.reply(&saved, "See you Monday"),
        json!({"status": "accepted"})
    );
    let (code, second) = w.operation(&["2"]);
    assert_eq!(
        (code, &second["outcome"]),
        (0, &json!("accepted")),
        "{second}"
    );
    assert_eq!(w.submissions(), 2);
    assert!(listed(&w).is_empty());
}

#[test]
fn a_sent_finding_on_a_message_already_read_back_advances_nothing_more() {
    // §FS-sending.4: the read-back advanced it once; the finding of `sent` adds nothing.
    let w = World::new();
    let saved = unknown_monday(&w);
    let (_, op) = w.operation(&["1"]);
    let own = op["native_id"].as_str().unwrap().to_owned();
    let ids = [THREAD[0], THREAD[1], THREAD[2], own.as_str()];
    let copy = owners(&own, "2026-10-07T12:00:00Z", "See you Monday");
    w.deliver(&ids, vec![copy]);
    let current = w.target("k1");
    assert_eq!(current["generation"], 4, "{current}");
    assert_eq!(w.resolve(1, "sent"), 0);
    assert_eq!(w.target("k1"), current, "the same descriptor");
    let note = "mail-me: stale: newer message from owner@example.org: \"See you Monday\"; \
                nothing sent";
    let stale = json!({"status": "refused", "note": note});
    assert_eq!(w.reply(&saved, "Sorry, wrong date"), stale);
    let accepted = json!({"status": "accepted"});
    assert_eq!(w.reply(&current, "Sorry, wrong date"), accepted);
    assert_eq!(w.submissions(), 2);
}

#[test]
fn a_replay_after_a_merge_answers_its_own_unknown_never_the_other_rows_acceptance() {
    // §FS-sending.5.1, §FS-sending.9: k1 and k2 counted apart, so k1's draft is k1's operation.
    let w = World::new();
    let (a, b) = ("<a@supplier.example.org>", "<b@supplier.example.org>");
    w.deliver(
        &[a],
        vec![supplier(a, "2026-10-13T09:00:00Z", "Ten crates ready.")],
    );
    w.deliver(
        &[b],
        vec![supplier(b, "2026-10-13T09:05:00Z", "Invoice attached.")],
    );
    let (on_k1, on_k2) = (w.target("k1"), w.target("k2"));
    assert_eq!(
        (&on_k1["generation"], &on_k2["generation"]),
        (&json!(1), &json!(1))
    );
    w.script(json!({"do": "unknown", "why": "no reply after the final dot"}));
    let unknown = json!({"status": "unknown", "note":
        "mail-me: operation 1 may have reached the network; resolve it with akoe resolve"});
    assert_eq!(w.reply(&on_k1, "Thanks!"), unknown);
    assert_eq!(w.reply(&on_k2, "Thanks!"), json!({"status": "accepted"}));
    // Late evidence shows the two to be one thread; ephor replays k1's saved target.
    w.deliver(&[a, b], vec![]);
    assert_eq!(
        w.target("k2"),
        w.target("k1"),
        "one descriptor for both rows"
    );
    assert_eq!(
        w.reply(&on_k1, "Thanks!"),
        unknown,
        "never operation 2's acceptance"
    );
    assert_eq!(w.submissions(), 2);
    assert_eq!(listed(&w), [1], "attention still asks about operation 1");
}
