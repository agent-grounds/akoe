//! A person's commands against the built `akoed`, run as the test's own user,
//! who owns every socket: what each does, prints and exits
//! (§FS-interfaces.7, §FS-interfaces.7.1).

use akoe_testkit::Akoed;
use serde_json::{Value, json};

use super::{ACCOUNT, MAIL_SOURCING, MAIN, OWNER, Ran, SUPPLIER, Session, mail, mailbox};

/// The supplier's threads, one message each.
fn threads(s: &Session, n: usize) {
    for k in 1..=n {
        let id = format!("<o{k}@supplier.example.org>");
        let at = format!("2026-12-0{k}T08:00:00Z");
        s.command(mailbox(
            &[&id],
            vec![mail(&id, SUPPLIER, OWNER, &at, "How many sacks?")],
        ));
    }
}

/// The ids `akoe-forge messages` reports.
fn reported(s: &Session) -> Vec<String> {
    s.messages()
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_owned())
        .collect()
}

/// A person's answer: indented JSON (§FS-interfaces.7.1).
fn indented(ran: &Ran) -> Value {
    assert!(ran.out.lines().count() > 1 || ran.out == "{}\n", "{ran:?}");
    ran.json()
}

#[test]
fn retire_takes_the_row_key_as_ephor_shows_it_or_the_account_and_the_unit() {
    // §FS-interfaces.7's example: the supplier thread is finished; the answer names the unit.
    let s = Session::new();
    threads(&s, 3);
    let s = s.started();
    assert_eq!(reported(&s), ["k1", "k2", "k3"]);
    let by_row = s.akoe(&["retire", "mail-sourcing:k1"]);
    assert_eq!(by_row.code, 0, "{by_row:?}");
    assert_eq!(indented(&by_row), json!({"account": ACCOUNT, "unit": "k1"}));
    let by_unit = s.akoe(&["retire", ACCOUNT, "k2"]);
    assert_eq!(by_unit.code, 0, "{by_unit:?}");
    assert_eq!(
        indented(&by_unit),
        json!({"account": ACCOUNT, "unit": "k2"})
    );
    assert_eq!(reported(&s), ["k3"], "the retired threads leave the answer");
    let no_source = s.akoe(&["retire", "mail-me:k3"]);
    assert_eq!(no_source.code, 5, "a provider no source has: {no_source:?}");
    assert_eq!(no_source.line(), "akoe: no such source: mail-me");
    let no_unit = s.akoe(&["retire", ACCOUNT, "k9"]);
    assert_eq!(no_unit.code, 5, "{no_unit:?}");
    assert_eq!(no_unit.line(), "mail-sourcing: no such conversation: k9");
    let no_account = s.akoe(&["retire", "mail-other", "k3"]);
    assert_eq!(no_account.code, 5, "{no_account:?}");
    assert_eq!(reported(&s), ["k3"]);
}

#[test]
fn purge_deletes_only_a_retired_unit_s_words() {
    // §FS-interfaces.7: purge works on a retired unit; on any other it is refused.
    let s = Session::new();
    threads(&s, 1);
    let s = s.started();
    assert_eq!(reported(&s), ["k1"]);
    let early = s.akoe(&["purge", "mail-sourcing:k1"]);
    assert_eq!(early.code, 2, "{early:?}");
    assert_eq!(
        early.line(),
        "akoe: refused: purge: the unit is not retired; nothing deleted"
    );
    let early = s.akoe(&["purge", ACCOUNT, "k1"]);
    assert_eq!(early.code, 2, "{early:?}");
    assert!(
        early.line().starts_with("mail-sourcing: refused: "),
        "{early:?}"
    );
    assert_eq!(s.akoe(&["retire", ACCOUNT, "k1"]).code, 0);
    let purged = s.akoe(&["purge", ACCOUNT, "k1"]);
    assert_eq!(purged.code, 0, "{purged:?}");
    assert_eq!(indented(&purged), json!({"account": ACCOUNT, "unit": "k1"}));
}

#[test]
fn resolve_records_one_finding_on_an_unknown_and_refuses_any_other() {
    // §FS-interfaces.7: resolve, with the exits akoe gives its answers.
    let s = Session::new().started();
    s.command(json!({"do": "unknown", "why": "the connection reset after the final dot"}));
    assert_eq!(s.send_lead("lead-1", "One sack.").code, 6);
    assert_eq!(s.send_lead("lead-2", "Two sacks.").code, 0);
    let listed = s.akoe(&["attention"]);
    assert_eq!(listed.code, 0, "{listed:?}");
    let envelope = listed.json();
    let items = &envelope["matters"][0]["data"]["items"];
    assert_eq!(items.as_array().map(Vec::len), Some(1), "{envelope}");
    assert_eq!(
        items[0]["resolve"],
        json!("sudo -u akoe akoe resolve mail-sourcing 1 sent|not-sent")
    );
    let done = s.akoe(&["resolve", ACCOUNT, "1", "sent"]);
    assert_eq!(done.code, 0, "{done:?}");
    assert_eq!(indented(&done), json!({}), "done prints {{}}");
    let again = s.akoe(&["resolve", ACCOUNT, "1", "sent"]);
    assert_eq!(again.code, 0, "the same finding again is done: {again:?}");
    let other = s.akoe(&["resolve", ACCOUNT, "1", "not-sent"]);
    assert_eq!(other.code, 2, "{other:?}");
    assert!(
        other.line().starts_with("mail-sourcing: refused: "),
        "{other:?}"
    );
    let accepted = s.akoe(&["resolve", ACCOUNT, "2", "not-sent"]);
    assert_eq!(
        accepted.code, 2,
        "an operation that is not unknown: {accepted:?}"
    );
    let missing = s.akoe(&["resolve", ACCOUNT, "9", "sent"]);
    assert_eq!(missing.code, 5, "{missing:?}");
    assert_eq!(missing.line(), "mail-sourcing: no such operation: 9");
    assert_eq!(
        s.akoe(&["attention"]).json(),
        json!({"v": 1, "matters": []})
    );
}

#[test]
fn attention_lists_a_quota_past_its_warning_level_and_a_full_one() {
    // §FS-record.4.3: while the quota is full, or past the warning level declared beside it,
    // akoe:attention lists it and asks for the person. §FS-interfaces.8.1: its command names
    // a purge or raising the level passed, and the level raised and reloaded clears it.
    let declared = |lines: &str| {
        let senders = "senders = [\"crop-warden\"]\n";
        MAIL_SOURCING.replace(senders, &format!("{senders}{lines}"))
    };
    for (lines, raised, bytes, full, level) in [
        (
            "quota = \"1 TiB\"\nquota_warning = \"1 KiB\"\n",
            "quota = \"1 TiB\"\nquota_warning = \"99%\"\n",
            1_u64 << 40,
            false,
            "quota_warning",
        ),
        (
            "quota = \"1 KiB\"\n",
            "quota = \"1 TiB\"\n",
            1024,
            true,
            "quota",
        ),
    ] {
        let account = declared(lines);
        let s = Session::with(MAIN, &[(ACCOUNT, &account)]).started();
        let listed = s.akoe(&["attention"]);
        assert_eq!(listed.code, 0, "{listed:?}");
        let envelope = listed.json();
        assert_eq!(
            envelope["needs_response"],
            json!(true),
            "{lines}: {envelope}"
        );
        let items = envelope["matters"][0]["data"]["items"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(items.len(), 1, "{lines}: {envelope}");
        assert_eq!(items[0]["item"], json!("quota"), "{envelope}");
        assert_eq!(items[0]["bytes"], json!(bytes), "{envelope}");
        assert_eq!(items[0]["full"], json!(full), "{envelope}");
        assert_eq!(
            items[0]["resolve"],
            json!(format!(
                "sudo -u akoe akoe purge mail-sourcing <conversation>, \
                 or raise {level} in mail-sourcing.toml and run sudo -u akoe akoe reload"
            ))
        );
        s.d.write_config(MAIN, &[(ACCOUNT, &declared(raised))])
            .unwrap();
        assert_eq!(s.akoe(&["reload"]).code, 0);
        let quiet = s.akoe(&["attention"]).json();
        assert_eq!(quiet, json!({"v": 1, "matters": []}), "{raised}");
    }
    // The quota taken away: the trouble clears and nothing is listed.
    let s = Session::with(MAIN, &[(ACCOUNT, &declared("quota = \"1 KiB\"\n"))]).started();
    assert_eq!(
        s.akoe(&["attention"]).json()["matters"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    s.d.write_config(MAIN, &[(ACCOUNT, MAIL_SOURCING)]).unwrap();
    assert_eq!(s.akoe(&["reload"]).code, 0);
    let quiet = s.akoe(&["attention"]).json();
    assert_eq!(quiet, json!({"v": 1, "matters": []}), "no quota declared");
}

#[test]
fn ack_gap_refuses_a_gap_the_account_does_not_have() {
    // §FS-interfaces.7: ack-gap records a gap's interval; a mail account has none to record.
    let s = Session::new().started();
    let ran = s.akoe(&["ack-gap", ACCOUNT, "1", "--receipt", "7"]);
    assert_eq!(ran.code, 2, "{ran:?}");
    assert_eq!(
        ran.line(),
        "mail-sourcing: refused: no gap 1 on this account; nothing acknowledged"
    );
    let status = indented(&s.akoe(&["status"]));
    assert_eq!(status["accounts"][0]["gaps"], json!([]));
}

#[test]
fn reset_identity_asks_for_the_name_again_and_issues_new_ids() {
    // §FS-interfaces.7: reset-identity gives the account's conversations new ids.
    let s = Session::new();
    threads(&s, 1);
    let s = s.started();
    assert_eq!(reported(&s), ["k1"]);
    let wrong = s.akoe_typing(&["reset-identity", ACCOUNT], "mail-me\n");
    assert_eq!(wrong.code, 2, "{wrong:?}");
    assert!(wrong.err.contains("nothing changed"), "{wrong:?}");
    assert_eq!(reported(&s), ["k1"], "nothing changed");
    let reset = s.akoe_typing(&["reset-identity", ACCOUNT], "mail-sourcing\n");
    assert_eq!(reset.code, 0, "{reset:?}");
    assert_eq!(reset.json(), json!({"account": ACCOUNT, "epoch": 2}));
    let after = reported(&s);
    assert_eq!(after.len(), 1);
    assert_ne!(after, ["k1"], "a new id: {after:?}");
}

#[test]
fn reload_applies_a_changed_configuration_and_names_what_it_changed() {
    // §FS-interfaces.7: `akoe reload` applies a configuration edited with sudoedit.
    let s = Session::new().started();
    let rhei = s.body("rhei", b"Two sacks.");
    let send_as_rhei = |key: &str| {
        s.akoe(&[
            "send",
            "--account",
            ACCOUNT,
            "--as",
            "rhei",
            "--key",
            key,
            "--to",
            SUPPLIER,
            "--body-file",
            &rhei,
        ])
    };
    assert_eq!(send_as_rhei("rhei-1").code, 2, "rhei is not a sender yet");
    let edited = MAIL_SOURCING.replace(r#"["crop-warden"]"#, r#"["crop-warden", "rhei"]"#);
    s.d.write_config(MAIN, &[(ACCOUNT, &edited)]).unwrap();
    let reload = s.akoe(&["reload"]);
    assert_eq!(reload.code, 0, "{reload:?}");
    assert_eq!(
        indented(&reload),
        json!({"started": [], "stopped": [], "changed": [ACCOUNT]})
    );
    let show = indented(&s.akoe(&["config", "show"]));
    assert_eq!(
        show["accounts"][0]["senders"],
        json!(["crop-warden", "rhei"])
    );
    let sent = send_as_rhei("rhei-2");
    assert_eq!(sent.code, 0, "{sent:?}");
    assert_eq!(
        indented(&s.akoe(&["reload"]))["changed"],
        json!([]),
        "nothing new"
    );
}

#[test]
fn config_show_and_status_report_the_scope_read_and_whether_it_vouches() {
    // §FS-interfaces.7's example: all delivered mail from the beginning, Archive and Sent.
    let s = Session::new().started();
    let show = s.akoe(&["config", "show"]);
    assert_eq!(show.code, 0, "{show:?}");
    let account = &indented(&show)["accounts"][0];
    assert_eq!(account["account"], json!(ACCOUNT));
    let scope = &account["scopes"][0];
    assert_eq!(scope["start_date"], json!(null), "from the beginning");
    let mail = &scope["network"];
    assert_eq!(mail["selection"], json!("all-delivered"));
    assert_eq!(mail["archive"], json!("Archive"));
    assert_eq!(mail["sent"], json!("Sent"));
    assert_eq!(mail["folders"], json!(["INBOX"]));
    assert_eq!(account["acknowledged_gaps"], json!([]));
    let status = s.akoe(&["status"]);
    assert_eq!(status.code, 0, "{status:?}");
    let account = &indented(&status)["accounts"][0];
    assert_eq!(account["vouches"], json!(true));
    assert_eq!(account["unknown_operations"], json!([]));
}

#[test]
fn status_before_anything_is_paired_prints_an_empty_account_list() {
    // §FS-loop.1.1's example: after the install nothing is paired, as indented JSON.
    let mut d = Akoed::new().expect("the test binaries are built");
    d.start().unwrap();
    let status = Ran::of(d.akoe(&["status"], None).unwrap());
    assert_eq!(status.code, 0, "{status:?}");
    assert_eq!(status.out, "{\n  \"accounts\": []\n}\n", "{status:?}");
}
