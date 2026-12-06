//! `reload` and `restore` wait a bounded time for an account's actor to finish
//! what it holds: an attempt that does not end leaves the account running as
//! it was, answered as not restarted or not restored, and a later `reload`
//! restarts it; while it is out, a request for it is answered `cannot-vouch`,
//! restarting, never not-found; and `backup` waits for the restart rather than
//! skip the account (§AR-overview.5.1, §AR-ledger.3, §AR-rpc.3).

use std::time::Duration;

use akoe_model::{OperationNumber, Outcome};
use akoe_rpc::request::{ReloadRequest, SendRequest, StatusRequest};
use akoe_rpc::{ClientError, ErrorCode};
use serde_json::json;

use super::{MAIL_ME, MAIN, akoe_operation, command, daemon, eventually};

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
