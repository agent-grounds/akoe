//! §FS-interfaces.3.2's table through `akoe-forge reply`: every outcome is a
//! typed answer that exits 0 and is a `reply_response` of ephor's vendored
//! schema, `refused` naming the account and ending `; nothing sent`; and a
//! non-zero exit only where Akoe could not answer at all, printing no answer,
//! so ephor holds the send as uncertain, or could not answer yet, as for a
//! reply whose header read did not finish while an identical one waits to
//! read them (§FS-sending.11.1).

use serde_json::{Value, json};

use crate::sending::{MAIL_ME, World, account, supplier, supplier_thread, text, within};

fn refused(note: &str) -> Value {
    json!({"status": "refused", "note": note})
}

#[test]
fn accepted_and_unknown_now_or_earlier_answer_alike() {
    // §FS-interfaces.3.2: `accepted` and `unknown`, now or earlier, exit 0.
    let w = World::new();
    supplier_thread(&w);
    let target = w.target("k1");
    let accepted = json!({"status": "accepted"});
    assert_eq!(w.reply(&target, "Thanks, confirmed."), accepted);
    assert_eq!(w.reply(&target, "Thanks, confirmed."), accepted);
    let next = w.target("k1");
    w.script(json!({"do": "fault", "point": "reset"}));
    let unknown = json!({"status": "unknown", "note":
        "mail-me: operation 2 may have reached the network; resolve it with akoe resolve"});
    assert_eq!(w.reply(&next, "And the invoice?"), unknown);
    assert_eq!(w.reply(&next, "And the invoice?"), unknown);
    assert_eq!(w.submissions(), 2);
}

#[test]
fn an_identity_reset_keeps_the_ledger_and_a_draft_from_before_finds_its_acceptance() {
    // §FS-sending.10.2's example: the second press after a reset sends nothing.
    let w = World::new();
    supplier_thread(&w);
    let draft = w.target("k1");
    let accepted = json!({"status": "accepted"});
    assert_eq!(w.reply(&draft, "Thanks, confirmed."), accepted);
    // The person types the account's name again to go on (§FS-names.4.3).
    let reset = w.d.akoe(&["reset-identity", MAIL_ME], Some("mail-me\n"));
    assert!(reset.unwrap().status.success());
    let rows = w.refresh();
    assert_eq!(rows[0]["id"], "k1b", "a new row name: {rows:?}");
    assert_eq!(w.reply(&draft, "Thanks, confirmed."), accepted);
    assert_eq!(w.submissions(), 1);
    assert_eq!(w.operation(&["1"]).0, 0, "still in the ledger");
}

#[test]
fn a_network_rejection_and_a_bad_descriptor_are_refused_with_nothing_sent() {
    // §FS-interfaces.3.2's refused row: rejected, other account or version, no conversation.
    let w = World::new();
    supplier_thread(&w);
    let target = w.target("k1");
    w.script(json!({"do": "fault", "point": "content"}));
    let note = "mail-me: operation 1 was rejected by the network: the network refused the \
                message; nothing sent";
    assert_eq!(w.reply(&target, "Thanks, confirmed."), refused(note));
    let mut other = target.clone();
    other["account"] = json!("0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60");
    let note = "mail-me: the reply target names another account; nothing sent";
    assert_eq!(w.reply(&other, "Thanks."), refused(note));
    let mut newer = target.clone();
    newer["akoe"] = json!(2);
    let note = "mail-me: the reply target is of akoe version 2, which this akoe does not know; \
                nothing sent";
    assert_eq!(w.reply(&newer, "Thanks."), refused(note));
    let mut gone = target.clone();
    gone["conversation"] = json!(99);
    let note = "mail-me: no such conversation: 99; nothing sent";
    assert_eq!(w.reply(&gone, "Thanks."), refused(note));
    assert_eq!(w.submissions(), 1, "only the rejected attempt");
}

#[test]
fn a_full_record_quota_refuses_a_reply() {
    // §FS-interfaces.3.2's refused row: a full record quota (§FS-record.4.3).
    let mut w = World::new();
    supplier_thread(&w);
    let target = w.target("k1");
    w.reconfigure(&account("quota = 1\n"));
    let note = "mail-me: record quota 1 bytes reached; nothing sent";
    assert_eq!(w.reply(&target, "Thanks, confirmed."), refused(note));
    assert_eq!(w.submissions(), 0);
}

#[test]
fn an_account_that_cannot_send_refuses_a_reply_and_offers_no_descriptor() {
    // §FS-interfaces.3.2's refused row: an account that cannot send, here with no SMTP server.
    let mut w = World::new();
    supplier_thread(&w);
    let target = w.target("k1");
    let smtp = "smtp = { host = \"smtp.example.org\" }\n";
    w.reconfigure(&account("").replace(smtp, ""));
    let rows = w.refresh();
    assert!(rows[0]["threads"][0].get("reply").is_none(), "{rows:?}");
    let note = "mail-me: this account cannot send; nothing sent";
    assert_eq!(w.reply(&target, "Thanks, confirmed."), refused(note));
    assert_eq!(w.submissions(), 0);
}

#[test]
fn a_restored_account_holds_a_new_reply_as_unknown_naming_the_copy() {
    // §FS-interfaces.3.2's restored row, playing §FS-record.2.3's example.
    let w = World::new();
    supplier_thread(&w);
    let target = w.target("k1");
    let accepted = json!({"status": "accepted"});
    assert_eq!(w.reply(&target, "Thanks, confirmed."), accepted);
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    assert_eq!(w.akoe(&["backup", dir]).0, 0);
    // A thread first seen after the copy.
    let b1 = "<b1@example.com>";
    w.deliver(&[b1], vec![supplier(b1, "2026-10-08T09:00:00Z", "Crates?")]);
    let later = w.target("k2");
    assert_eq!(w.akoe(&["restore", dir]).0, 0);
    assert_eq!(
        w.reply(&target, "Thanks, confirmed."),
        accepted,
        "the copy holds it"
    );
    let next = w.target("k1");
    for (descriptor, words) in [(&next, "See you Monday"), (&later, "Ten crates.")] {
        let held = w.reply(descriptor, words);
        assert_eq!(held["status"], "unknown", "{held}");
        let note = held["note"].as_str().unwrap();
        let date = note
            .strip_prefix("mail-me: restored from a copy of ")
            .and_then(|r| {
                r.strip_suffix(
                    "; this reply may have gone out after the copy; check \
                 what was sent since and run akoe release-restore mail-me",
                )
            })
            .unwrap_or_else(|| panic!("{note}"));
        assert!(date.parse::<akoe_model::CalendarDate>().is_ok(), "{note}");
    }
    assert_eq!(w.submissions(), 1, "nothing new went out");
    assert_eq!(w.akoe(&["release-restore", MAIL_ME]).0, 0);
    assert_eq!(w.reply(&next, "See you Monday"), accepted);
    assert_eq!(w.submissions(), 2);
}

/// Asserts `out` is a failure ephor holds as uncertain: exit `code`, no
/// answer on stdout, and one stderr line with a word ephor looks for.
fn failed(out: &std::process::Output, code: i32, starts: &str) {
    assert_eq!(out.status.code(), Some(code), "{}", text(out));
    assert!(out.stdout.is_empty(), "{}", text(out));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.starts_with(starts), "{err}");
    let words = ["failed", "refused", "cannot", "unable to"];
    assert!(words.iter().any(|w| err.contains(w)), "{err}");
}

#[test]
fn only_a_request_akoe_cannot_answer_exits_non_zero() {
    // §FS-interfaces.3.2, §FS-interfaces.1.1.1: unreachable, unknown account, malformed.
    let mut w = World::new();
    supplier_thread(&w);
    let target = w.target("k1");
    let mut elsewhere = w.block().clone();
    elsewhere["account"] = json!("mail-other");
    let request = akoe_testkit::ephor::reply(&elsewhere, "", &target, "Thanks.");
    let unknown_account = w.forge_reply(&request.to_string());
    failed(&unknown_account, 1, "mail-other: failed: no such account");
    failed(&w.forge_reply("Thanks."), 1, "akoe-forge: failed: ");
    let mut untargeted: Value = serde_json::from_str(&w.reply_request(&target, "Thanks.")).unwrap();
    untargeted.as_object_mut().unwrap().remove("target");
    failed(
        &w.forge_reply(&untargeted.to_string()),
        1,
        "mail-me: failed: ",
    );
    w.d.stop().unwrap();
    failed(
        &w.forge_reply(&w.reply_request(&target, "Thanks.")),
        69,
        "mail-me: ",
    );
    assert_eq!(w.submissions(), 0);
}

/// What a request whose header read did not finish says while an identical
/// one waits to read them (§FS-sending.11.1).
const ASK_AGAIN: &str = "cannot vouch: the newest message's headers were not read, and an \
                         identical request reads them now; ask again";

/// Two identical requests `run` makes on [`supplier_thread`], whose newest
/// message's headers Akoe reads from the server: the first's read does not
/// finish while the second waits to read them, then the second's does. The
/// first's result and the second's.
///
/// The fake holds the first's read while the test waits, so each wait is
/// `within`, both reads are released before either request is joined (the
/// fake hands each release to the reads in order, the second kept until that
/// read comes), and the waits are asserted only after: a failure fails the
/// test rather than leave a request waiting on a hold nothing releases.
fn read_behind<T: Send>(w: &World, run: impl Fn() -> T + Sync) -> (T, T) {
    w.script(json!({"do": "hang-headers"}));
    w.script(json!({"do": "hang-headers"}));
    let (read, behind, first, second) = std::thread::scope(|s| {
        let first = s.spawn(&run);
        let read = within(|| w.records("headers").len() == 1);
        let second = s.spawn(&run);
        let behind = read && within(|| w.d.log().matches("needs-headers").count() == 2);
        w.script(json!({"do": "release-headers", "finished": false}));
        w.script(json!({"do": "release-headers", "finished": true}));
        (read, behind, first.join(), second.join())
    });
    assert!(read, "timed out waiting for the first header read");
    assert!(behind, "timed out waiting for the second to wait behind it");
    (first.unwrap(), second.unwrap())
}

#[test]
fn a_reply_whose_header_read_did_not_finish_while_its_twin_reads_them_is_never_refused() {
    // §FS-sending.11.1: answered "ask again", nothing admitted for it, and `akoe-forge` exits
    // non-zero, never `refused`, since the identical reply still to read them is then sent.
    let w = World::new();
    supplier_thread(&w);
    let target = w.target("k1");
    let request = w.reply_request(&target, "Thanks, confirmed.");
    let (first, second) = read_behind(&w, || w.forge_reply(&request));
    failed(&first, 1, &format!("mail-me: {ASK_AGAIN}\n"));
    assert_eq!(second.status.code(), Some(0), "{}", text(&second));
    assert_eq!(w.typed(&second), json!({"status": "accepted"}));
    assert_eq!(w.submissions(), 1);
    assert_eq!(
        w.reply(&target, "Thanks, confirmed."),
        json!({"status": "accepted"}),
        "ephor's replay finds what the other came to"
    );
    assert_eq!(w.submissions(), 1);
}

#[test]
fn an_akoe_send_reply_whose_header_read_did_not_finish_while_its_twin_reads_them_asks_again() {
    // §FS-sending.11.1: `akoe send --reply-to` exits 4 saying "ask again", nothing admitted.
    let w = World::new();
    supplier_thread(&w);
    let target = w.target("k1").to_string();
    let file = w.body_file("reply.txt", b"Thanks, confirmed.");
    let args = [
        "send",
        "--account",
        MAIL_ME,
        "--as",
        "crop-warden",
        "--key",
        "lead-12-reply-1",
        "--body-file",
        &file,
        "--reply-to",
        &target,
    ];
    let ((code, out, err), second) = read_behind(&w, || w.akoe(&args));
    assert_eq!((code, &out), (4, &Value::Null), "{err}");
    assert_eq!(err.trim_end(), format!("mail-me: {ASK_AGAIN}"));
    assert_eq!(
        (second.0, &second.1["outcome"]),
        (0, &json!("accepted")),
        "{}",
        second.2
    );
    assert_eq!(w.submissions(), 1);
}
