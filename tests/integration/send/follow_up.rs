//! The follow-up an acceptance owes, the Sent filing of an ordinary IMAP
//! account, is done once by the pass after the acceptance and is not done
//! again across a restart; the message is never submitted twice; the timer
//! passes over each account on its own, and a pass waiting on the network
//! holds no restart of its account (§AR-ledger.3, §AR-ledger.3.1,
//! §AR-overview.5.1).

use std::time::Duration;

use akoe_rpc::request::{MessagesRequest, ReloadRequest, SendRequest};
use akoe_testkit::Akoed;
use serde_json::json;

use super::{MAIL_ME, MAIN, akoe_send, command, daemon, eventually, records};

#[test]
fn an_acceptance_files_its_sent_copy_once_as_a_follow_up() {
    let (mut d, fake) = daemon();
    d.start().unwrap();
    let (code, out) = akoe_send(&d, "lead-20", "ana@example.com", "Seven sacks.");
    assert_eq!(code, 0, "{out}");
    eventually("the Sent filing", || {
        !records(&fake, "follow-up").is_empty()
    });
    let filed = records(&fake, "follow-up");
    assert_eq!(filed, vec![json!({"record": "follow-up", "operation": 1})]);
    d.restart().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(
        records(&fake, "follow-up").len(),
        1,
        "done, so not owed again"
    );
    assert_eq!(fake.submissions().unwrap(), 1);
}

/// `mail-shop` before `mail-me`, both on the fake network.
const TWO: &str = r#"accounts = ["mail-shop", "mail-me"]

[identities]
mail = ["owner@example.org", "shop@example.org"]
"#;

fn send(account: &str, key: &str) -> SendRequest {
    SendRequest {
        account: account.parse().unwrap(),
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
fn the_timer_passes_over_each_account_on_its_own() {
    // §AR-ledger.3.1: mail-shop's actor is held by a read that does not end; the timer's
    // pass over it waits, and mail-me's owed filing is done on the timer all the same.
    let mut d = Akoed::new().expect("the test binaries are built");
    let shop = MAIL_ME
        .replace("owner@example.org", "shop@example.org")
        .replace("provider = \"mail-me\"", "provider = \"mail-shop\"");
    d.write_config(TWO, &[("mail-shop", &shop), ("mail-me", MAIL_ME)])
        .unwrap();
    let (shop, me) = (d.fake("mail-shop").unwrap(), d.fake("mail-me").unwrap());
    d.start_with(&[("AKOE_FOLLOW_UP_EVERY_MS", "100")]).unwrap();
    command(&shop, json!({"do": "hang-read"}));
    let read = {
        let c = d.client();
        std::thread::spawn(move || {
            c.call(MessagesRequest {
                account: "mail-shop".parse().unwrap(),
                scope: "all".parse().unwrap(),
            })
        })
    };
    eventually("mail-shop's read", || records(&shop, "read").len() == 1);
    command(
        &me,
        json!({"do": "follow-up-fails", "why": "APPEND timed out"}),
    );
    let sent = d.client().call(send("mail-me", "lead-1"));
    assert!(sent.is_ok(), "{sent:?}");
    eventually("mail-me's filing, tried again on the timer", || {
        records(&me, "follow-up").len() == 2
    });
    command(&shop, json!({"do": "release-read"}));
    assert!(read.join().unwrap().is_ok());
}

#[test]
fn a_pass_waiting_on_the_network_holds_no_restart_of_its_account() {
    // §AR-overview.5.1: a follow-up the server never answers holds the pass, not the
    // account's actor, so a reload restarts the account rather than wait it out.
    let (mut d, fake) = daemon();
    d.start_with(&[("AKOE_RESTART_WAIT_MS", "1000")]).unwrap();
    command(&fake, json!({"do": "hang-follow-up"}));
    let sent = d.client().call(send("mail-me", "lead-1"));
    assert!(sent.is_ok(), "{sent:?}");
    eventually("the filing, held", || {
        records(&fake, "follow-up").len() == 1
    });
    let edited = MAIL_ME.replace("archive = \"Archive\"", "archive = \"Old\"");
    d.write_config(MAIN, &[("mail-me", &edited)]).unwrap();
    let reloaded = d
        .client()
        .with_timeout(Duration::from_secs(30))
        .call(ReloadRequest {});
    match reloaded {
        Ok(r) => assert_eq!(r.changed, ["mail-me".parse().unwrap()]),
        Err(e) => panic!("the pass held mail-me's restart: {e:?}"),
    }
    command(&fake, json!({"do": "release-follow-up"}));
    assert_eq!(fake.submissions().unwrap(), 1);
}
