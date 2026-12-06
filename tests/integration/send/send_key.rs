//! `akoe send` under a caller key: accepted once and replayed from the
//! ledger, a different payload under the key refused, a project not among
//! the account's senders refused, and the conversation issued at admission
//! answered whatever the outcome (§AR-overview.4.2, §AR-ledger.1,
//! §AR-ledger.2).

use serde_json::json;

use super::{akoe_send, command, daemon, log_is_clean};

#[test]
fn a_send_is_accepted_once_and_its_key_replays_the_acceptance() {
    let (mut d, fake) = daemon();
    d.start().unwrap();
    let body = "Two sacks of Agria.";
    let (code, out) = akoe_send(
        &d,
        "lead-12-outreach-1",
        "orders@supplier.example.org",
        body,
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        (&out["operation"], &out["outcome"], &out["attempted_now"]),
        (&json!(1), &json!("accepted"), &json!(true))
    );
    assert!(out["accepted_at"].is_string(), "{out}");
    let conversation = out["conversation"].clone();
    assert!(conversation.is_string(), "{out}");
    let (code, again) = akoe_send(
        &d,
        "lead-12-outreach-1",
        "orders@supplier.example.org",
        body,
    );
    assert_eq!(code, 0, "{again}");
    assert_eq!(
        (
            &again["operation"],
            &again["attempted_now"],
            &again["conversation"]
        ),
        (&json!(1), &json!(false), &conversation)
    );
    assert_eq!(fake.submissions().unwrap(), 1);
    d.stop().unwrap();
    log_is_clean(&d, &[body, "lead-12-outreach-1"]);
}

#[test]
fn the_same_key_with_another_payload_or_another_project_is_refused() {
    let (mut d, fake) = daemon();
    d.start().unwrap();
    assert_eq!(akoe_send(&d, "lead-1", "bo@example.com", "Two sacks.").0, 0);
    let (code, out) = akoe_send(&d, "lead-1", "bo@example.com", "Three sacks.");
    assert_eq!(code, 2, "a different payload under the key: {out}");
    let file = d.home().join("body.txt");
    std::fs::write(&file, "Two sacks.").unwrap();
    let out = d
        .akoe(
            &[
                "send",
                "--account",
                "mail-me",
                "--as",
                "rhei",
                "--key",
                "lead-2",
                "--to",
                "bo@example.com",
                "--body-file",
                file.to_str().unwrap(),
            ],
            None,
        )
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("rhei is not among"),
        "{out:?}"
    );
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn an_unknown_send_answers_its_conversation_and_exits_6() {
    // §AR-rpc.2.5: send answers every outcome, with its conversation.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    command(&fake, json!({"do": "fault", "point": "reset"}));
    let (code, out) = akoe_send(&d, "lead-2", "ana@example.com", "Six sacks.");
    assert_eq!((code, &out["outcome"]), (6, &json!("unknown")), "{out}");
    assert!(out["conversation"].is_string(), "{out}");
    assert!(
        out["note"]
            .as_str()
            .unwrap()
            .contains("operation 1 may have reached")
    );
    let (code, again) = akoe_send(&d, "lead-2", "ana@example.com", "Six sacks.");
    assert_eq!(
        (code, &again["attempted_now"]),
        (6, &json!(false)),
        "{again}"
    );
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn an_empty_label_is_refused_at_admission_and_nothing_is_submitted() {
    // §AR-ledger.2 step 8: a label that names no room renders nothing, so no
    // operation is admitted that its Record could not finish (§AR-ledger.3.1).
    let (mut d, fake) = daemon();
    d.start().unwrap();
    let file = d.home().join("body.txt");
    std::fs::write(&file, "Two sacks.").unwrap();
    let send = |label: Option<&str>| {
        let mut args = vec![
            "send",
            "--account",
            "mail-me",
            "--as",
            "crop-warden",
            "--key",
            "lead-e",
            "--to",
            "bo@example.com",
            "--subject",
            "Seed",
            "--body-file",
            file.to_str().unwrap(),
        ];
        if let Some(label) = label {
            args.extend(["--label", label]);
        }
        d.akoe(&args, None).unwrap()
    };
    let out = send(Some(""));
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        "mail-me: refused: cannot render the message: the label is empty"
    );
    assert_eq!(fake.submissions().unwrap(), 0);
    let out = send(None);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(fake.submissions().unwrap(), 1);
    d.stop().unwrap();
}
