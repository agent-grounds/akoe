//! `backup`, `restore` and `release-restore` through `akoed`: a copy of every
//! store while it runs, a copy put back with only its account stopped, and
//! the hold that keeps a restored account from admitting anything new until a
//! person releases it (§AR-store.5, §AR-store.5.1, §AR-ledger.2).

use akoe_daemon::clock::wall_now;
use akoe_rpc::request::StatusRequest;
use akoe_testkit::Akoed;

use super::{MAIL_ME, json, lines, ran, seed_thread, store};

const MAIN: &str = r#"accounts = ["mail-me", "mail-shop"]

[identities]
mail = ["owner@example.org"]
"#;

const MAIL_SHOP: &str = r#"network = "mail"

[mail]
address = "shop@example.org"
imap = { host = "imap.example.org" }

[[scope]]
provider = "mail-shop"
folders = ["INBOX"]
selection = "all-delivered"
"#;

fn two_accounts() -> Akoed {
    let d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("mail-me", MAIL_ME), ("mail-shop", MAIL_SHOP)])
        .unwrap();
    d.fake("mail-me").unwrap();
    d.fake("mail-shop").unwrap();
    d
}

#[test]
fn a_restored_account_is_held_until_a_person_releases_it() {
    let mut d = two_accounts();
    let (_, k1) = seed_thread(&d);
    d.start().unwrap();
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    let out = d.akoe(&["backup", dir], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    let files = json(&out)["files"].clone();
    let me = copies.path().join("mail-me").join("store.sqlite");
    let shop = copies.path().join("mail-shop").join("store.sqlite");
    assert_eq!(files, serde_json::json!([me, shop]));
    let (code, _, err) = ran(&d.akoe(&["backup", dir], None).unwrap());
    assert_eq!(code, 2, "a copy is never overwritten: {err}");
    // A change after the copy, which the restore takes back.
    let out = d.akoe(&["retire", "mail-me", k1.as_str()], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    std::fs::remove_dir_all(copies.path().join("mail-shop")).unwrap();
    let out = d.akoe(&["restore", dir], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    assert_eq!(
        json(&out)["files"],
        serde_json::json!([d.store_path("mail-me")])
    );
    let status = d.client().call(StatusRequest {}).unwrap();
    let today = wall_now().date();
    assert_eq!(status.accounts[0].restored_from, Some(today));
    assert_eq!(status.accounts[1].restored_from, None);
    // Only the restored account's actor was stopped and started again.
    assert_eq!(lines(&d, "actor stopped", "mail-me"), 1);
    assert_eq!(lines(&d, "account started", "mail-me"), 2);
    assert_eq!(lines(&d, "actor stopped", "mail-shop"), 0);
    assert_eq!(lines(&d, "account started", "mail-shop"), 1);
    let (code, _, err) = ran(&d.akoe(&["release-restore", "mail-shop"], None).unwrap());
    assert_eq!(code, 2, "never restored: {err}");
    for _ in 0..2 {
        let out = d.akoe(&["release-restore", "mail-me"], None).unwrap();
        assert_eq!(ran(&out).0, 0, "{out:?}");
    }
    let status = d.client().call(StatusRequest {}).unwrap();
    assert_eq!(status.accounts[0].restored_from, None);
    d.stop().unwrap();
    let units = store(&d, "mail-me").read().unwrap().units().unwrap();
    assert!(!units[0].retired, "the copy predates the retirement");
    let restore = store(&d, "mail-me")
        .read()
        .unwrap()
        .account()
        .unwrap()
        .restore;
    assert!(restore.is_some_and(|r| r.released_at.is_some()));
    assert_eq!(
        d.log().matches("restore released account=mail-me").count(),
        1
    );
}

#[test]
fn a_directory_with_no_copy_restores_nothing() {
    let mut d = two_accounts();
    d.start().unwrap();
    let empty = tempfile::tempdir().unwrap();
    let (code, _, err) = ran(&d
        .akoe(&["restore", empty.path().to_str().unwrap()], None)
        .unwrap());
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("no copy"), "{err}");
    assert_eq!(lines(&d, "actor stopped", "mail-me"), 0);
}
