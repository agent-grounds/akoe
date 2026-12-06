//! `settle` through `akoe-forge`: `{}` when the move was taken or the thread
//! was already archived, and a refusal or a failure as a non-zero exit with
//! ephor's line; nothing in the record changes (§AR-overview.4.3,
//! §AR-forge.6, §AR-networks.4).

use serde_json::{Value, json};

use super::{MAIL_ME, command, daemon, daemon_with, forge_request, records, thread};
use akoe_testkit::Akoed;

/// `akoe-forge settle` of `target`: exit, stdout and stderr.
fn settle(d: &Akoed, target: Value) -> (i32, String, String) {
    let out = d.forge(&["settle"], &forge_request(target, None)).unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_settled_thread_prints_an_empty_object_and_a_refusal_exits_1() {
    let (mut d, fake) = daemon();
    let t = thread(
        &d,
        &["<o1@supplier.example.org>", "<o2@supplier.example.org>"],
        true,
    );
    d.start().unwrap();
    let id = json!(t.id.as_str());
    let (code, out, _) = settle(&d, id.clone());
    assert_eq!((code, out.trim()), (0, "{}"));
    let settled = records(&fake, "settle");
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0]["conversation"], json!(t.key.0));
    command(&fake, json!({"do": "settle", "answer": "no-move"}));
    let (code, _, err) = settle(&d, id.clone());
    assert_eq!(
        (code, err.trim()),
        (
            1,
            "mail-me: refused: settle: this IMAP server does not offer MOVE"
        )
    );
    command(&fake, json!({"do": "settle", "answer": "failed"}));
    let (code, _, err) = settle(&d, id.clone());
    assert_eq!(code, 1);
    assert!(err.starts_with("mail-me: settle failed: "), "{err}");
    // Asked again, the move finishes.
    assert_eq!(settle(&d, id).0, 0);
    let (code, _, err) = settle(&d, json!("k99"));
    assert_ne!(code, 0, "{err}");
    assert!(err.contains("no such conversation"), "{err}");
    assert_eq!(fake.submissions().unwrap(), 0);
}

#[test]
fn settle_refuses_a_scope_without_an_archive_and_a_chat_before_the_network() {
    // §AR-overview.4.3: refused with a diagnosis, before the network.
    let no_archive = MAIL_ME.replace("archive = \"Archive\"\n", "");
    let (mut d, fake) = daemon_with(&no_archive);
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    let (code, _, err) = settle(&d, json!(t.id.as_str()));
    assert_eq!(
        (code, err.trim()),
        (
            1,
            "mail-me: refused: settle: no archive folder in this account's scope"
        )
    );
    let (code, _, err) = settle(&d, json!("15550142@s.whatsapp.net~4"));
    assert_eq!(
        (code, err.trim()),
        (1, "mail-me: refused: settle: a chat is never archived")
    );
    assert!(
        records(&fake, "settle").is_empty(),
        "the network was not asked"
    );
}
