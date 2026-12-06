//! Admission's refusals end to end, each through `akoe-forge reply` as ephor
//! posts: a stale never-sent draft names what moved past it (§FS-sending.5.3,
//! §FS-sending.4), with no override but typing again (§FS-sending.5.5); a
//! generation an operation uses refuses other words, and a definite failure
//! frees it (§FS-sending.5.4); and an account with replies off refuses ephor
//! while crop-warden's `akoe send` goes on (§FS-sending.8).

use serde_json::{Value, json};

use crate::sending::{MAIL_ME, World, account, log_is_clean, named_account, supplier};

const H: &str = "<h@supplier.example.org>";
const M: &str = "<m@supplier.example.org>";

/// The supplier's mail H offering €100, read by ephor's refresh: the draft's
/// descriptor, at generation 1.
fn offer(w: &World) -> Value {
    w.deliver(
        &[H],
        vec![supplier(H, "2026-10-13T09:00:00Z", "€100 for the lot.")],
    );
    let draft = w.target("k1");
    assert_eq!(draft["generation"], 1);
    draft
}

fn refused(note: &str) -> Value {
    json!({"status": "refused", "note": note})
}

#[test]
fn a_draft_older_than_the_supplier_s_newer_mail_is_refused_naming_it() {
    // §FS-sending.5.3's example, as §FS-interfaces.3.2's: M reached Akoe after ephor's refresh.
    let w = World::new();
    let draft = offer(&w);
    w.deliver(&[H, M], vec![supplier(M, "2026-10-13T10:00:00Z", "€1,000")]);
    // A program's poll reads M; ephor has not refreshed since the draft.
    assert_eq!(w.akoe(&["wait", "--account", MAIL_ME, "--after", ""]).0, 0);
    let note = "mail-me: stale: newer message from orders@supplier.example.org: \"€1,000\"; \
                nothing sent";
    assert_eq!(w.reply(&draft, "I accept €100"), refused(note));
    assert_eq!(w.submissions(), 0);
    assert_eq!(w.operation(&["1"]).0, 5, "nothing admitted");
    let log = w.d.log();
    assert!(log.contains("mail-me conv=1 op=- refused=stale"), "{log}");
    log_is_clean(&w, &["€1,000", "I accept"]);
    // §FS-sending.5.5's example: no override; typed again, it is admitted at 2.
    let typed = w.target("k1");
    assert_eq!(typed["generation"], 2);
    assert_eq!(
        w.reply(&typed, "I accept €100"),
        json!({"status": "accepted"})
    );
    assert_eq!(w.submissions(), 1);
}

#[test]
fn the_refusal_names_what_first_moved_past_the_draft_not_the_newest() {
    // §FS-sending.5.3: what moved need not be the thread's newest message.
    let w = World::new();
    let draft = offer(&w);
    let n = "<n@supplier.example.org>";
    let later = supplier(n, "2026-10-13T11:00:00Z", "Or €900 today.");
    w.deliver(
        &[H, M, n],
        vec![supplier(M, "2026-10-13T10:00:00Z", "€1,000"), later],
    );
    assert_eq!(w.target("k1")["generation"], 3);
    let note = "mail-me: stale: newer message from orders@supplier.example.org: \"€1,000\"; \
                nothing sent";
    assert_eq!(w.reply(&draft, "I accept €100"), refused(note));
}

#[test]
fn a_reply_accepted_since_the_draft_makes_it_stale() {
    // §FS-sending.4's first example: "Can you deliver by Friday?" moved it to 2.
    let w = World::new();
    let draft = offer(&w);
    let typed = w.target("k1");
    let friday = w.reply(&typed, "Can you deliver by Friday?");
    assert_eq!(friday, json!({"status": "accepted"}));
    assert_eq!(w.target("k1")["generation"], 2);
    let note =
        "mail-me: stale: operation 1 was accepted: \"Can you deliver by Friday?\"; nothing sent";
    assert_eq!(w.reply(&draft, "I accept €100"), refused(note));
    assert_eq!(w.submissions(), 1);
}

#[test]
fn a_used_generation_refuses_other_words_until_a_definite_failure_frees_it() {
    // §FS-sending.5.4's example, and its rule that a rejected operation uses nothing.
    let w = World::new();
    let draft = offer(&w);
    w.script(json!({"do": "hang"}));
    let monday = w.spawn_reply(&draft, "See you Monday");
    crate::sending::eventually("the attempt", || w.submissions() == 1);
    let note = "mail-me: blocked: operation 1 is being attempted; nothing sent";
    assert_eq!(w.reply(&draft, "See you Tuesday"), refused(note));
    w.script(json!({"do": "release", "outcome": "rejected"}));
    let out = monday.wait_with_output().unwrap();
    assert_eq!(w.typed(&out)["status"], "refused");
    // Rejected, it never took effect: a corrected draft goes at the same generation.
    let corrected = w.reply(&draft, "See you Tuesday");
    assert_eq!(corrected, json!({"status": "accepted"}));
    assert_eq!(w.submissions(), 2);
}

#[test]
fn replies_off_refuses_ephor_and_crop_warden_still_sends() {
    // §FS-sending.8's second example: drafts become text to copy; `akoe send` goes on.
    let mut w = World::new();
    let saved = offer(&w);
    w.reconfigure(&account("replies = false\n"));
    let rows = w.refresh();
    assert!(rows[0]["threads"][0].get("reply").is_none(), "{rows:?}");
    let note = "mail-me: replies are off on this account; nothing sent";
    assert_eq!(w.reply(&saved, "Thanks, confirmed."), refused(note));
    let file = w.body_file("lead.txt", b"Seed potatoes?");
    let (code, out, err) = w.akoe(&[
        "send",
        "--account",
        MAIL_ME,
        "--as",
        "crop-warden",
        "--key",
        "lead-12-outreach-1",
        "--to",
        "orders@supplier.example.org",
        "--subject",
        "Seed potatoes",
        "--body-file",
        &file,
    ]);
    assert_eq!((code, &out["outcome"]), (0, &json!("accepted")), "{err}");
    assert_eq!(w.submissions(), 1);
}

#[test]
fn an_account_whose_file_is_silent_answers_ephor_and_admits_no_program() {
    // §FS-sending.8.1: `replies` true and `senders` empty when the file does not say.
    let w = World::named(MAIL_ME, &named_account(MAIL_ME, ""), &[]);
    let draft = offer(&w);
    assert_eq!(w.reply(&draft, "Thanks."), json!({"status": "accepted"}));
    let file = w.body_file("lead.txt", b"Seed potatoes?");
    let (code, _, err) = w.akoe(&[
        "send",
        "--account",
        MAIL_ME,
        "--as",
        "crop-warden",
        "--key",
        "lead-1",
        "--to",
        "orders@supplier.example.org",
        "--body-file",
        &file,
    ]);
    assert_eq!(code, 2, "{err}");
    let line = "mail-me: refused: crop-warden is not among this account's senders";
    assert_eq!(err.trim_end(), line);
    assert_eq!(w.submissions(), 1);
}

#[test]
fn a_draft_on_either_row_before_a_merge_is_stale_naming_the_merge() {
    // §FS-sending.4's merge bullet and §FS-sending.5.3: named by the other id and when.
    let w = World::new();
    let p1 = "<p1@supplier.example.org>";
    w.deliver(
        &[H],
        vec![supplier(H, "2026-10-13T09:00:00Z", "€100 for the lot.")],
    );
    w.deliver(
        &[p1],
        vec![supplier(p1, "2026-10-13T09:05:00Z", "Invoice attached.")],
    );
    let (on_k1, on_k2) = (w.target("k1"), w.target("k2"));
    // Late evidence shows the two to be one thread.
    w.deliver(&[H, p1], vec![]);
    let after = w.target("k1");
    assert_eq!(w.target("k2"), after, "one descriptor for both rows");
    for (draft, other) in [(&on_k1, "k2"), (&on_k2, "k1")] {
        let answer = w.reply(draft, "I accept €100");
        let note = answer["note"].as_str().unwrap_or_default();
        let named = format!("mail-me: stale: found to be one thread with {other} at ");
        assert!(note.starts_with(&named), "{answer}");
        assert!(note.ends_with("; nothing sent"), "{answer}");
    }
    assert_eq!(w.submissions(), 0);
}
