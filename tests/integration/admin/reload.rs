//! `reload` through `akoed`: the accounts a changed configuration adds are
//! started, the ones it drops stopped and the ones whose file changed
//! restarted, and every other account's actor runs on; a configuration that
//! does not load changes nothing; a pairing waiting on its person holds no
//! account, and a view waiting behind another account's read holds none
//! either, so a reload meanwhile restarts it at once (§AR-rpc.2,
//! §AR-overview.3, §AR-overview.5, §AR-overview.5.1).

use std::sync::mpsc;
use std::time::Duration;

use akoe_model::OperationNumber;
use akoe_rpc::answer_admin::{PairProgress, PairReply};
use akoe_rpc::request::{
    AttentionRequest, MessagesRequest, OperationRef, OperationRequest, PairRequest, ReloadRequest,
    StatusRequest,
};
use akoe_rpc::{ClientError, ErrorCode};
use akoe_testkit::Akoed;
use serde_json::json;

use super::{MAIL_ME, daemon, json, lines, ran};

fn mail(name: &str, folder: &str) -> String {
    format!(
        "network = \"mail\"\n\n[mail]\naddress = \"{name}@example.org\"\n\
         imap = {{ host = \"imap.example.org\" }}\n\n[[scope]]\nprovider = \"{name}\"\n\
         folders = [\"{folder}\"]\nselection = \"all-delivered\"\n"
    )
}

fn main_file(accounts: &[&str]) -> String {
    let listed: Vec<String> = accounts.iter().map(|a| format!("\"{a}\"")).collect();
    format!(
        "accounts = [{}]\n\n[identities]\nmail = [\"owner@example.org\"]\n",
        listed.join(", ")
    )
}

fn names(d: &Akoed) -> Vec<String> {
    let status = d.client().call(StatusRequest {}).unwrap();
    status
        .accounts
        .iter()
        .map(|a| a.account.to_string())
        .collect()
}

#[test]
fn reload_starts_stops_and_restarts_only_what_changed() {
    let mut d = Akoed::new().expect("the test binaries are built");
    let (shop, old) = (mail("mail-shop", "INBOX"), mail("mail-old", "INBOX"));
    let main = main_file(&["mail-me", "mail-shop", "mail-old"]);
    d.write_config(
        &main,
        &[
            ("mail-me", MAIL_ME),
            ("mail-shop", &shop),
            ("mail-old", &old),
        ],
    )
    .unwrap();
    for a in ["mail-me", "mail-shop", "mail-old", "mail-new"] {
        d.fake(a).unwrap();
    }
    d.start().unwrap();
    let (orders, new) = (mail("mail-shop", "Orders"), mail("mail-new", "INBOX"));
    let main = main_file(&["mail-new", "mail-me", "mail-shop"]);
    d.write_config(
        &main,
        &[
            ("mail-me", MAIL_ME),
            ("mail-shop", &orders),
            ("mail-new", &new),
        ],
    )
    .unwrap();
    let out = d.akoe(&["reload"], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    assert_eq!(
        json(&out),
        json!({"started": ["mail-new"], "stopped": ["mail-old"], "changed": ["mail-shop"]})
    );
    assert_eq!(
        names(&d),
        ["mail-new", "mail-me", "mail-shop"],
        "the new order"
    );
    assert_eq!(lines(&d, "actor stopped", "mail-old"), 1);
    assert_eq!(lines(&d, "actor stopped", "mail-shop"), 1);
    assert_eq!(lines(&d, "account started", "mail-shop"), 2);
    assert_eq!(lines(&d, "account started", "mail-new"), 1);
    // mail-me's file did not change, so its actor ran on.
    assert_eq!(lines(&d, "actor stopped", "mail-me"), 0);
    assert_eq!(lines(&d, "account started", "mail-me"), 1);
    // Nothing changed since: nothing moves.
    let out = d.akoe(&["reload"], None).unwrap();
    assert_eq!(
        json(&out),
        json!({"started": [], "stopped": [], "changed": []})
    );
    assert!(
        d.log().contains("reloaded started=0 stopped=0 changed=0"),
        "{}",
        d.log()
    );
}

#[test]
fn a_configuration_that_does_not_load_is_refused_whole() {
    let mut d = Akoed::new().expect("the test binaries are built");
    d.write_config(&main_file(&["mail-me"]), &[("mail-me", MAIL_ME)])
        .unwrap();
    d.fake("mail-me").unwrap();
    d.start().unwrap();
    let broken = format!("{MAIL_ME}password = \"hunter2\"\n");
    d.write_config(&main_file(&["mail-me"]), &[("mail-me", &broken)])
        .unwrap();
    let (code, _, err) = ran(&d.akoe(&["reload"], None).unwrap());
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("nothing changed") && err.contains("password"),
        "{err}"
    );
    assert!(
        !err.contains("hunter2"),
        "the refusal never quotes a value: {err}"
    );
    assert_eq!(names(&d), ["mail-me"]);
    assert_eq!(lines(&d, "actor stopped", "mail-me"), 0);
}

#[test]
fn a_pairing_at_its_prompt_holds_no_account_and_a_reload_restarts_it_at_once() {
    // §AR-overview.5.1: pair takes the account again once the person confirms.
    let mut d = daemon();
    d.start().unwrap();
    let (asked, go) = (mpsc::channel(), mpsc::channel::<()>());
    let (asked_tx, asked_rx) = asked;
    let (go_tx, go_rx) = go;
    let pairing = {
        let c = d.client();
        std::thread::spawn(move || {
            let request = PairRequest {
                account: "mail-me".parse().unwrap(),
            };
            c.pair(request, |p| match p {
                PairProgress::Prompt { secret: true, .. } => {
                    asked_tx.send(()).unwrap();
                    go_rx.recv().unwrap();
                    Some(PairReply::Text {
                        text: String::new(),
                    })
                }
                _ => None,
            })
        })
    };
    asked_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the password prompt");
    // mail-me's file changes while the person has not answered.
    let edited = MAIL_ME.replace("archive = \"Archive\"", "archive = \"Old\"");
    d.write_config(super::MAIN, &[("mail-me", &edited)])
        .unwrap();
    let reloaded = d
        .client()
        .with_timeout(Duration::from_secs(10))
        .call(ReloadRequest {});
    go_tx.send(()).unwrap();
    let reloaded = reloaded.expect("the reload does not wait on the pairing");
    assert_eq!(reloaded.changed, ["mail-me".parse().unwrap()]);
    match pairing.join().unwrap() {
        Err(ClientError::Rpc(e)) => assert_eq!(e.code, ErrorCode::Refused, "{}", e.message),
        other => panic!("an empty password is refused: {other:?}"),
    }
    assert_eq!(names(&d), ["mail-me"]);
}

#[test]
fn a_view_waiting_on_one_account_holds_no_other_and_a_reload_restarts_it_at_once() {
    // §AR-overview.5.1: status and attention reach each account at its own visit, so while
    // they wait behind a read on mail-me, mail-idle, idle, is restarted, never still busy.
    let mut d = Akoed::new().expect("the test binaries are built");
    let main = main_file(&["mail-me", "mail-idle"]);
    let idle = mail("mail-idle", "INBOX");
    d.write_config(&main, &[("mail-me", MAIL_ME), ("mail-idle", &idle)])
        .unwrap();
    let slow = d.fake("mail-me").unwrap();
    d.fake("mail-idle").unwrap();
    d.start_with(&[("AKOE_RESTART_WAIT_MS", "1000"), ("AKOE_NOTE_VISITS", "1")])
        .unwrap();
    crate::script::send(&slow, json!({"do": "hang-read"}));
    let read = {
        let c = d.client();
        let request = MessagesRequest {
            account: "mail-me".parse().unwrap(),
            scope: "all".parse().unwrap(),
        };
        std::thread::spawn(move || c.call(request))
    };
    let reads = || {
        let records = std::fs::read_to_string(slow.dir().join("records.jsonl"));
        records
            .unwrap_or_default()
            .matches(r#""record":"read""#)
            .count()
    };
    eventually("the read", || reads() == 1);
    let status = {
        let c = d.client();
        std::thread::spawn(move || c.call(StatusRequest {}))
    };
    let attention = {
        let c = d.client();
        std::thread::spawn(move || c.call(AttentionRequest {}))
    };
    // Both wait behind mail-me's read, in its inbox, before the reload begins (§AR-testing.5.1).
    eventually("status and attention behind the read", || {
        queued(&d, "mail-me", "status") == 1 && queued(&d, "mail-me", "attention") == 1
    });
    let moved = mail("mail-idle", "Orders");
    d.write_config(&main, &[("mail-me", MAIL_ME), ("mail-idle", &moved)])
        .unwrap();
    let reload = {
        let c = d.client();
        std::thread::spawn(move || c.call(ReloadRequest {}))
    };
    eventually("mail-idle stopped, or found busy", || {
        lines(&d, "actor stopped", "mail-idle") + lines(&d, "actor still busy", "mail-idle") > 0
    });
    // Its new actor is put in place before the read ends: attention reaching mail-idle while it
    // is out for its restart fails `unavailable`, as it must (§AR-overview.5.1).
    eventually("mail-idle in place again", || in_place(&d, "mail-idle"));
    // The reload tells mail-me, unchanged, its identities anew once its read ends.
    crate::script::send(&slow, json!({"do": "release-read"}));
    let reloaded = reload.join().unwrap();
    let reloaded = reloaded.expect("mail-idle holds nothing, so it is restarted");
    assert_eq!(reloaded.changed, ["mail-idle".parse().unwrap()]);
    assert!(read.join().unwrap().is_ok());
    let status = status.join().unwrap().unwrap();
    assert_eq!(status.accounts.len(), 2, "{status:?}");
    assert!(attention.join().unwrap().is_ok());
    assert_eq!(lines(&d, "actor still busy", "mail-idle"), 0, "{}", d.log());
}

/// Whether `account`'s actor answers a request for it, here operation 1, which it has not
/// recorded, rather than `akoed` answering it `unavailable`, out for its restart
/// (§AR-overview.5.1).
fn in_place(d: &Akoed, account: &str) -> bool {
    let request = OperationRequest {
        account: account.parse().unwrap(),
        which: OperationRef::Number(OperationNumber(1)),
    };
    match d.client().call(request) {
        Err(ClientError::Rpc(e)) if e.code == ErrorCode::NotFound => true,
        Err(ClientError::Rpc(e)) if e.code == ErrorCode::Unavailable => false,
        other => panic!("{account}: operation 1 is not recorded: {other:?}"),
    }
}

/// How many visits to `account` serving `method` were put in its inbox, as an `akoed` run with
/// `AKOE_NOTE_VISITS=1` logs them (§AR-testing.5.1).
fn queued(d: &Akoed, account: &str, method: &str) -> usize {
    let note = format!("visit queued account={account} method={method}");
    d.log().lines().filter(|l| l.ends_with(&note)).count()
}

/// Waits up to ten seconds for `done`.
fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(
            std::time::Instant::now() < until,
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
