//! `reload` and `restore` wait a bounded time for an account's actor to finish
//! what it holds: an attempt that does not end leaves the account running as
//! it was, answered as not restarted or not restored, and a later `reload`
//! restarts it; while it is out, a request for it is answered `unavailable`,
//! restarting, never not-found, and a reply through `akoe-forge` exits
//! non-zero, never `refused`, as on an account whose store did not reopen;
//! `status` and `config-show` still list it, and `attention` fails rather than
//! leave its items out, as it does for a request taken in as `akoed` stops;
//! and `backup` waits for the restart rather than skip the account
//! (§AR-overview.5.1, §AR-ledger.3, §AR-rpc.3, §AR-rpc.2.4, §AR-forge.3).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use akoe_model::{OperationNumber, Outcome};
use akoe_rpc::frame::encode_request;
use akoe_rpc::request::{
    AttentionRequest, ConfigShowRequest, ReloadRequest, ReplyRequest, SendRequest, StatusRequest,
};
use akoe_rpc::{ClientError, ErrorCode};
use serde_json::json;

use super::{MAIL_ME, MAIN, akoe_operation, command, daemon, eventually, forge_request, thread};

fn request(key: &str) -> SendRequest {
    SendRequest {
        account: "mail-me".parse().unwrap(),
        as_project: "crop-warden".parse().unwrap(),
        key: key.parse().unwrap(),
        to: vec!["ana@example.com".into()],
        cc: vec![],
        subject: Some("Seed potatoes".into()),
        label: None,
        body: "Two sacks, please.".into(),
        reply_to: None,
    }
}

#[test]
fn a_restart_waits_a_bounded_time_and_a_busy_account_runs_on_as_it_was() {
    let (mut d, fake) = daemon();
    d.start_with(&[("AKOE_RESTART_WAIT_MS", "2000")]).unwrap();
    command(&fake, json!({"do": "hang"}));
    let first = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-1")))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    let edited = MAIL_ME.replace("archive = \"Archive\"", "archive = \"Old\"");
    d.write_config(MAIN, &[("mail-me", &edited)]).unwrap();
    let reload = {
        let c = d.client().with_timeout(Duration::from_secs(30));
        std::thread::spawn(move || c.call(ReloadRequest {}))
    };
    // Out for its restart, mail-me is restarting, not unknown.
    eventually("restarting", || {
        let out = d
            .akoe(&["operation", "--account", "mail-me", "1"], None)
            .unwrap();
        out.status.code() == Some(4) && String::from_utf8_lossy(&out.stderr).contains("restarting")
    });
    let copies = tempfile::tempdir().unwrap();
    let backup = {
        let (akoe, dir) = (d.binaries().akoe.clone(), copies.path().to_owned());
        let (home, sockets) = (d.home().to_owned(), d.socket_dir().dir().to_owned());
        std::thread::spawn(move || {
            std::process::Command::new(akoe)
                .arg("backup")
                .arg(dir)
                .env(akoe_testkit::akoed::HOME_ENV, home)
                .env(akoe_rpc::AKOE_SOCKET_DIR, sockets)
                .output()
                .unwrap()
        })
    };
    match reload.join().unwrap() {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::Internal);
            assert!(e.message.contains("mail-me") && e.message.contains("not restarted"));
        }
        other => panic!("the busy account is not restarted: {other:?}"),
    }
    // The backup waited for the restart to end, and copied mail-me.
    let backed = backup.join().unwrap();
    assert!(backed.status.success(), "{backed:?}");
    assert!(copies.path().join("mail-me").join("store.sqlite").is_file());
    // mail-me runs on as it was, and its attempt is recorded.
    let (code, view) = akoe_operation(&d, &["--key", "lead-1"]);
    assert_eq!((code, &view["state"]), (6, &json!("attempting")), "{view}");
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    let answer = first.join().unwrap().unwrap();
    assert_eq!(
        (answer.operation, answer.outcome),
        (Some(OperationNumber(1)), Outcome::Accepted)
    );
    // Its file still differs from what runs, so the next reload restarts it.
    let again = d.client().call(ReloadRequest {}).unwrap();
    assert_eq!(again.changed, ["mail-me".parse().unwrap()]);
}

#[test]
fn a_restore_whose_actor_is_busy_puts_no_copy_under_its_open_store() {
    // §AR-overview.5.1: "a restore puts no copy under its open store".
    let (mut d, fake) = daemon();
    d.start_with(&[("AKOE_RESTART_WAIT_MS", "1000")]).unwrap();
    // A copy taken before the send, so a store swapped under the actor would lose it.
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    let out = d.akoe(&["backup", dir], None).unwrap();
    assert!(out.status.success(), "{out:?}");
    command(&fake, json!({"do": "hang"}));
    let first = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-1")))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    let out = d.akoe(&["restore", dir], None).unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(70), "{out:?}");
    assert!(
        err.contains(
            "mail-me: its actor was still busy after 1 seconds; it runs on as it was, \
             not restored"
        ),
        "{err}"
    );
    // The account runs on as it was: not held as restored, its attempt still its own.
    let status = d.client().call(StatusRequest {}).unwrap();
    assert_eq!(status.accounts[0].restored_from, None, "{status:?}");
    let (code, view) = akoe_operation(&d, &["--key", "lead-1"]);
    assert_eq!((code, &view["state"]), (6, &json!("attempting")), "{view}");
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    let answer = first.join().unwrap().unwrap();
    assert_eq!(
        (answer.operation, answer.outcome),
        (Some(OperationNumber(1)), Outcome::Accepted)
    );
    let (code, view) = akoe_operation(&d, &["--key", "lead-1"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
    d.stop().unwrap();
    assert!(!d.log().contains("restored account=mail-me"), "{}", d.log());
}

/// Edits `mail-me`'s file, so the next `reload` restarts it.
fn edit_mail_me(d: &akoe_testkit::Akoed) {
    let edited = MAIL_ME.replace("archive = \"Archive\"", "archive = \"Old\"");
    d.write_config(MAIN, &[("mail-me", &edited)]).unwrap();
}

/// `akoe-forge reply` with `target` and `text`: its exit, stdout and stderr.
fn forge(d: &akoe_testkit::Akoed, target: &serde_json::Value, text: &str) -> (i32, String, String) {
    let out = d
        .forge(&["reply"], &forge_request(target.clone(), Some(text)))
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_reply_replayed_while_its_account_restarts_is_never_refused() {
    // §AR-forge.3, §AR-rpc.3: out for its restart, the account has no ledger to look in,
    // so the replay of operation 1, accepted meanwhile, exits non-zero and is held.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start_with(&[("AKOE_RESTART_WAIT_MS", "6000")]).unwrap();
    command(&fake, json!({"do": "hang"}));
    let text = "Ten crates, please.";
    let first = {
        let c = d.client();
        let request = ReplyRequest {
            account: "mail-me".parse().unwrap(),
            target: t.target(),
            text: text.into(),
        };
        std::thread::spawn(move || c.call(request))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    edit_mail_me(&d);
    let reload = {
        let c = d.client().with_timeout(Duration::from_secs(30));
        std::thread::spawn(move || c.call(ReloadRequest {}))
    };
    eventually("restarting", || {
        let out = d
            .akoe(&["operation", "--account", "mail-me", "1"], None)
            .unwrap();
        out.status.code() == Some(4) && String::from_utf8_lossy(&out.stderr).contains("restarting")
    });
    let (code, out, err) = forge(&d, &t.target(), text);
    assert_eq!(code, 1, "no lookup ran, so no typed answer: {out}");
    assert!(!out.contains("refused"), "never refused: {out}");
    assert_eq!(
        err.trim_end(),
        "mail-me: cannot vouch: the account is restarting; ask again"
    );
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    let answer = first.join().unwrap().unwrap();
    assert_eq!(answer.outcome, Outcome::Accepted);
    let _ = reload.join().unwrap();
    assert_eq!(
        forge(&d, &t.target(), text),
        (0, "{\"status\":\"accepted\"}\n".to_owned(), String::new()),
        "once back, the replay is answered from the ledger"
    );
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn a_reply_replayed_on_an_account_whose_store_did_not_reopen_is_never_refused() {
    // §AR-forge.3, §AR-overview.5.1: an unopened store leaves no ledger to look in.
    let (mut d, fake) = daemon();
    let t = thread(&d, &["<o1@supplier.example.org>"], true);
    d.start().unwrap();
    let text = "Ten crates, please.";
    let accepted = (0, "{\"status\":\"accepted\"}\n".to_owned(), String::new());
    assert_eq!(forge(&d, &t.target(), text), accepted);
    // A file where mail-me's store directory was, so the reload cannot open it again.
    let dir = d.store_path("mail-me").parent().unwrap().to_owned();
    let aside = dir.with_extension("aside");
    std::fs::rename(&dir, &aside).unwrap();
    std::fs::write(&dir, "not a directory").unwrap();
    edit_mail_me(&d);
    let reloaded = d.akoe(&["reload"], None).unwrap();
    assert_eq!(reloaded.status.code(), Some(70), "{reloaded:?}");
    let (code, out, err) = forge(&d, &t.target(), text);
    assert_eq!(code, 1, "no lookup ran, so no typed answer: {out}");
    assert!(!out.contains("refused"), "never refused: {out}");
    assert!(
        err.starts_with("mail-me: cannot vouch: the store at") && err.contains("akoe reload"),
        "{err}"
    );
    std::fs::remove_file(&dir).unwrap();
    std::fs::rename(&aside, &dir).unwrap();
    let reloaded = d.akoe(&["reload"], None).unwrap();
    assert_eq!(reloaded.status.code(), Some(0), "{reloaded:?}");
    assert_eq!(forge(&d, &t.target(), text), accepted);
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn an_account_out_for_its_restart_stays_in_every_view() {
    // §AR-overview.5.1: status and config-show still list it, as restarting, and
    // attention fails rather than answer a list without its items, which would end the row.
    let (mut d, fake) = daemon();
    d.start_with(&[("AKOE_RESTART_WAIT_MS", "6000")]).unwrap();
    command(
        &fake,
        json!({"do": "unknown", "why": "the session timed out"}),
    );
    let unknown = d.client().call(request("lead-0")).unwrap();
    assert_eq!(unknown.outcome, Outcome::Unknown);
    let listed = d.client().call(AttentionRequest {}).unwrap();
    assert_eq!(listed.items.len(), 1, "{listed:?}");
    command(&fake, json!({"do": "hang"}));
    let first = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-1")))
    };
    eventually("the submission", || fake.submissions().unwrap() == 2);
    edit_mail_me(&d);
    let reload = {
        let c = d.client().with_timeout(Duration::from_secs(30));
        std::thread::spawn(move || c.call(ReloadRequest {}))
    };
    eventually("restarting", || {
        let out = d
            .akoe(&["operation", "--account", "mail-me", "1"], None)
            .unwrap();
        out.status.code() == Some(4) && String::from_utf8_lossy(&out.stderr).contains("restarting")
    });
    match d.client().call(AttentionRequest {}) {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::Unavailable, "{e:?}");
            assert_eq!(
                e.message,
                "mail-me: cannot vouch: the account is restarting; ask again"
            );
        }
        other => panic!("never a list without mail-me's items: {other:?}"),
    }
    let status = d.client().call(StatusRequest {}).unwrap();
    assert_eq!(status.accounts.len(), 1, "{status:?}");
    assert!(!status.accounts[0].vouches, "{status:?}");
    assert_eq!(
        status.accounts[0].why_not.as_deref(),
        Some("the account is restarting; ask again")
    );
    let shown = d.client().call(ConfigShowRequest {}).unwrap();
    assert_eq!(shown.accounts.len(), 1, "{shown:?}");
    assert_eq!(shown.accounts[0].account.as_str(), "mail-me");
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    first.join().unwrap().unwrap();
    let _ = reload.join().unwrap();
    let listed = d.client().call(AttentionRequest {}).unwrap();
    assert_eq!(listed.items.len(), 1, "op 1 is listed again: {listed:?}");
}

#[test]
fn an_attention_request_taken_in_as_akoed_stops_fails_rather_than_answer_an_empty_list() {
    // §AR-rpc.2.4: an account out for akoed's stop is out, as for a restart, so a request
    // already taken in when the sockets close never answers a list without its items.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    // A hung attempt holds the account past the moment its actor is taken out.
    command(&fake, json!({"do": "hang"}));
    let hung = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-1")))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    let path = d.socket_dir().path(akoe_rpc::Socket::Read);
    let mut taken_in = UnixStream::connect(&path).unwrap();
    // Time for akoed to take the connection in: one still in the backlog closes with the
    // socket, and is no request taken in.
    std::thread::sleep(Duration::from_millis(300));
    let pid = d.pid().unwrap().to_string();
    let term = std::process::Command::new("kill")
        .args(["-TERM", &pid])
        .status();
    assert!(term.unwrap().success());
    eventually("the sockets closed", || !path.exists());
    std::thread::sleep(Duration::from_millis(100));
    let line = encode_request(&AttentionRequest {}.into());
    taken_in.write_all(line.as_bytes()).unwrap();
    let mut answer = String::new();
    BufReader::new(taken_in).read_line(&mut answer).unwrap();
    let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer["error"]["code"], "unavailable", "{answer}");
    assert_eq!(
        answer["error"]["message"],
        "mail-me: cannot vouch: the account is restarting; ask again"
    );
    assert!(hung.join().unwrap().is_err(), "akoed stopped during it");
    d.stop().unwrap();
}
