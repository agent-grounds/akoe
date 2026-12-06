//! `akoe backup`, `akoe restore` and `akoe release-restore` against the built
//! `akoed`: the example of §FS-record.2.3, played through `akoe-forge` as
//! ephor's `p` and through `akoe` as crop-warden's program states, with the
//! answers §FS-interfaces.4.1.1, §FS-interfaces.4.3, §FS-interfaces.4.3.2 and
//! §FS-interfaces.4.4 give a restored account.

use serde_json::{Value, json};

use super::{ACCOUNT, OWNER, Ran, SUPPLIER, Session, mail, mailbox};

/// The supplier's thread with the messages `words`, an hour apart.
fn supplier(s: &Session, words: &[&str]) {
    let ids: Vec<String> = (1..=words.len())
        .map(|n| format!("<o{n}@supplier.example.org>"))
        .collect();
    let messages = words
        .iter()
        .zip(&ids)
        .enumerate()
        .map(|(n, (w, id))| mail(id, SUPPLIER, OWNER, &format!("2026-12-01T0{n}:00:00Z"), w))
        .collect();
    let aliases: Vec<&str> = ids.iter().map(String::as_str).collect();
    s.command(mailbox(&aliases, messages));
}

/// The descriptor ephor holds for `k1` after a refresh.
fn descriptor(s: &Session) -> Value {
    s.messages()[0]["threads"][0]["reply"].clone()
}

/// The items `akoe attention` lists, and whether its row asks for the person.
fn attention(s: &Session) -> (Vec<Value>, bool) {
    let envelope = s.akoe(&["attention"]).json();
    let items = envelope["matters"][0]["data"]["items"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    (items, envelope["needs_response"] == json!(true))
}

fn person(s: &Session, args: &[&str]) -> Ran {
    let ran = s.akoe(args);
    assert_eq!(ran.code, 0, "{args:?}: {ran:?}");
    ran
}

#[test]
fn a_restored_account_answers_what_its_copy_holds_and_holds_the_rest_until_released() {
    // §FS-record.2.3's example: yesterday's copy restored; ephor's `p` and programs held.
    let s = Session::new();
    supplier(&s, &["Can you confirm two sacks?"]);
    let s = s.started();
    let before = descriptor(&s);
    let (code, confirmed) = s.reply(&before, "Thanks, confirmed.");
    assert_eq!((code, &confirmed), (0, &json!({"status": "accepted"})));
    assert_eq!(s.send_lead("lead-1", "One sack of Agria.").code, 0);
    let cursor = s
        .akoe(&["wait", "--account", ACCOUNT, "--after", ""])
        .json()["cursor"]
        .as_str()
        .unwrap()
        .to_owned();
    // The copy: every account's record, and no session.
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    let backup = person(&s, &["backup", dir]);
    let copy = copies.path().join(ACCOUNT).join("store.sqlite");
    assert_eq!(backup.json()["files"], json!([copy]));
    let mut held: Vec<String> = Vec::new();
    for entry in walk(copies.path()) {
        held.push(
            entry
                .strip_prefix(copies.path())
                .unwrap()
                .display()
                .to_string(),
        );
    }
    assert!(held.iter().all(|f| f.starts_with(ACCOUNT)), "{held:?}");
    assert!(!held.iter().any(|f| f.contains("secret")), "{held:?}");
    let again = s.akoe(&["backup", dir]);
    assert_eq!(again.code, 2, "a copy is never overwritten: {again:?}");
    // This morning, after the copy: the supplier wrote, and the owner answered.
    supplier(&s, &["Can you confirm two sacks?", "Delivery on Monday?"]);
    let after = descriptor(&s);
    let (code, monday) = s.reply(&after, "See you Monday");
    assert_eq!((code, &monday), (0, &json!({"status": "accepted"})));
    assert_eq!(s.submissions(), 3);
    // The disk failed; the owner restores yesterday's copy.
    let restore = person(&s, &["restore", dir]);
    assert_eq!(restore.json()["files"], json!([s.d.store_path(ACCOUNT)]));
    let status = s.akoe(&["status"]).json();
    let date = status["accounts"][0]["restored_from"]
        .as_str()
        .unwrap()
        .to_owned();
    // A replay of what the copy holds answers its recorded outcome.
    assert_eq!(
        s.reply(&before, "Thanks, confirmed."),
        (0, json!({"status": "accepted"}))
    );
    let replay = s.send_lead("lead-1", "One sack of Agria.");
    assert_eq!(
        (replay.code, &replay.json()["operation"]),
        (0, &json!(2)),
        "{replay:?}"
    );
    // Anything else is held: ephor holds the saved send for a person.
    let (code, held) = s.reply(&after, "See you Monday");
    assert_eq!(code, 0, "{held}");
    assert_eq!(
        held,
        json!({"status": "unknown", "note": format!(
            "mail-sourcing: restored from a copy of {date}; this reply may have gone out after \
             the copy; check what was sent since and run akoe release-restore mail-sourcing"
        )})
    );
    let new = s.send_lead("lead-2", "Two sacks of Agria.");
    assert_eq!(new.code, 6, "{new:?}");
    let out = new.json();
    assert_eq!(out["outcome"], json!("unknown"));
    assert_eq!(out["operation"], json!(null));
    assert_eq!(out["conversation"], json!(null));
    for which in [&["--key", "lead-2"][..], &["3"]] {
        let mut args = vec!["operation", "--account", ACCOUNT];
        args.extend_from_slice(which);
        let op = s.akoe(&args);
        assert_eq!(op.code, 6, "never 5: {op:?}");
        let view = op.json();
        assert_eq!(view["operation"], json!(null), "{view}");
        // §FS-interfaces.4.3.2: the operation's note, never the reply's.
        assert_eq!(
            view["note"],
            json!(format!(
                "restored from a copy of {date}; this operation may have been admitted after \
                 the copy; check what was sent since and run akoe release-restore mail-sourcing"
            )),
            "{view}"
        );
    }
    let wait = s.akoe(&["wait", "--account", ACCOUNT, "--after", &cursor]);
    assert_eq!(wait.code, 0, "a cursor from before the restore: {wait:?}");
    assert_eq!(wait.json()["incomparable"], json!(true));
    assert_eq!(s.submissions(), 3, "nothing went out while held");
    let (items, asks) = attention(&s);
    assert!(asks, "{items:?}");
    let restored: Vec<&Value> = items.iter().filter(|i| i["item"] == "restored").collect();
    assert_eq!(restored.len(), 1, "{items:?}");
    assert_eq!(
        restored[0]["resolve"],
        json!("sudo -u akoe akoe release-restore mail-sourcing")
    );
    // The owner finds this morning's reply in Sent and releases the account.
    let release = person(&s, &["release-restore", ACCOUNT]);
    assert_eq!(release.json(), json!({}));
    let (items, _) = attention(&s);
    assert!(items.iter().all(|i| i["item"] != "restored"), "{items:?}");
    let sent = s.send_lead("lead-2", "Two sacks of Agria.");
    assert_eq!(sent.code, 0, "{sent:?}");
    assert_eq!(s.submissions(), 4);
}

#[test]
fn a_directory_with_no_copy_restores_nothing_and_an_account_never_restored_is_not_released() {
    // §FS-record.2.3: restore puts back a copy backup wrote; release is for a restored account.
    let s = Session::new().started();
    let empty = tempfile::tempdir().unwrap();
    let ran = s.akoe(&["restore", empty.path().to_str().unwrap()]);
    assert_eq!(ran.code, 2, "{ran:?}");
    let ran = s.akoe(&["release-restore", ACCOUNT]);
    assert_eq!(ran.code, 2, "{ran:?}");
    assert!(
        ran.line().starts_with("mail-sourcing: refused: "),
        "{ran:?}"
    );
    assert_eq!(
        s.send_lead("lead-1", "One sack.").code,
        0,
        "nothing is held"
    );
}

#[test]
fn a_copy_that_is_no_store_leaves_the_account_s_store_as_it_was() {
    // §FS-interfaces.7.1: a copy that cannot be put in place leaves that account's store as it was.
    let s = Session::new().started();
    assert_eq!(s.send_lead("lead-1", "One sack of Agria.").code, 0);
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    let copy = copies.path().join(ACCOUNT).join("store.sqlite");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    let garbage = [0x42_u8; 8192];
    for bad in [&garbage[..], b""] {
        std::fs::write(&copy, bad).unwrap();
        let ran = s.akoe(&["restore", dir]);
        assert_ne!(ran.code, 0, "{ran:?}");
        assert!(
            ran.line()
                .starts_with("akoe: mail-sourcing: the copy was not restored: "),
            "{ran:?}"
        );
        let status = s.akoe(&["status"]).json();
        assert!(status["accounts"][0]["restored_from"].is_null(), "{status}");
        // The record is the old one: the lead it accepted is still answered from it.
        let replay = s.send_lead("lead-1", "One sack of Agria.");
        assert_eq!(
            (replay.code, &replay.json()["operation"]),
            (0, &json!(1)),
            "{replay:?}"
        );
    }
    let new = s.send_lead("lead-2", "Two sacks of Agria.");
    assert_eq!(new.code, 0, "nothing new is held: {new:?}");
    assert_eq!(s.submissions(), 2);
}

/// Every file under `dir`.
fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}
