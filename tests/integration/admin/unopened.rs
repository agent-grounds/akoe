//! An account whose store does not open again at a `reload` or a `restore`:
//! the command answers it as a defect naming it, and the account stays in the
//! configuration as not open until a later `reload` opens it, so no request,
//! status, configuration view, attention list or backup leaves it out; its
//! item keeps its time through reloads that fail again, and its leaving, as a
//! dropped account's items, moves the list's time on, as an added account's
//! items joining do (§AR-overview.5.1, §AR-rpc.2.4).

use akoe_model::{Interval, Timestamp};
use akoe_rpc::answer_read::{AttentionAnswer, AttentionWhat};
use akoe_rpc::request::{AttentionRequest, MessagesRequest, StatusRequest};
use akoe_rpc::{ClientError, ErrorCode};
use akoe_store::Store;
use akoe_testkit::Akoed;
use serde_json::json;

use super::{MAIL_ME, json, ran, seed_gap};

const MAIN: &str = r#"accounts = ["mail-me", "mail-shop"]

[identities]
mail = ["owner@example.org"]
"#;

fn shop(folder: &str) -> String {
    format!(
        "network = \"mail\"\n\n[mail]\naddress = \"shop@example.org\"\n\
         imap = {{ host = \"imap.example.org\" }}\n\n[[scope]]\nprovider = \"mail-shop\"\n\
         folders = [\"{folder}\"]\nselection = \"all-delivered\"\n"
    )
}

fn started() -> Akoed {
    let mut d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("mail-me", MAIL_ME), ("mail-shop", &shop("INBOX"))])
        .unwrap();
    d.fake("mail-me").unwrap();
    d.fake("mail-shop").unwrap();
    d.start().unwrap();
    d
}

/// Puts a file where `mail-shop`'s store directory is, so its store cannot be
/// opened again, as a disk or a permission would leave it; answers the undo.
fn break_store(d: &Akoed) -> impl FnOnce() {
    let dir = d.store_path("mail-shop").parent().unwrap().to_owned();
    let aside = dir.with_extension("aside");
    std::fs::rename(&dir, &aside).unwrap();
    std::fs::write(&dir, "not a directory").unwrap();
    move || {
        std::fs::remove_file(&dir).unwrap();
        std::fs::rename(&aside, &dir).unwrap();
    }
}

/// Every view still names `mail-shop`, as an account whose store is not open.
fn still_declared(d: &Akoed) {
    let status = d.client().call(StatusRequest {}).unwrap();
    let names: Vec<String> = status
        .accounts
        .iter()
        .map(|a| a.account.to_string())
        .collect();
    assert_eq!(names, ["mail-me", "mail-shop"]);
    let why = status.accounts[1].why_not.clone().unwrap_or_default();
    assert!(!status.accounts[1].vouches, "{status:?}");
    assert!(why.contains("cannot be used"), "{why}");
    match d.client().call(MessagesRequest {
        account: "mail-shop".parse().unwrap(),
        scope: "all".parse().unwrap(),
    }) {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(
                e.code,
                ErrorCode::Unavailable,
                "never no such account: {e:?}"
            );
            assert!(e.message.contains("cannot be used"), "{e:?}");
        }
        other => panic!("answered: {other:?}"),
    }
    let out = d.akoe(&["config", "show"], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    assert_eq!(json(&out)["accounts"][1]["account"], "mail-shop");
    let scopes = &json(&out)["accounts"][1]["scopes"];
    assert_eq!(scopes.as_array().map(Vec::len), Some(1), "{scopes}");
    let attention = d.client().call(AttentionRequest {}).unwrap();
    let item = attention
        .items
        .iter()
        .find(|i| i.account.as_str() == "mail-shop")
        .unwrap_or_else(|| panic!("not listed: {attention:?}"));
    assert_eq!(
        (&item.what, item.asks, item.resolve.as_str()),
        (&AttentionWhat::Unopened, true, "sudo -u akoe akoe reload")
    );
    let copies = tempfile::tempdir().unwrap();
    let (code, _, err) = ran(&d
        .akoe(&["backup", copies.path().to_str().unwrap()], None)
        .unwrap());
    assert_eq!(code, 70, "never a backup that leaves it out: {err}");
    assert!(
        err.contains("mail-shop") && err.contains("nothing written"),
        "{err}"
    );
    assert!(!copies.path().join("mail-me").exists(), "nothing written");
}

#[test]
fn an_account_that_does_not_open_at_a_reload_stays_declared_until_one_opens_it() {
    let d = started();
    let undo = break_store(&d);
    d.write_config(
        MAIN,
        &[("mail-me", MAIL_ME), ("mail-shop", &shop("Orders"))],
    )
    .unwrap();
    let (code, _, err) = ran(&d.akoe(&["reload"], None).unwrap());
    assert_eq!(code, 70, "{err}");
    assert!(err.contains("mail-shop: the store at"), "{err}");
    still_declared(&d);
    // Once the store can be opened, the next reload starts it.
    undo();
    let out = d.akoe(&["reload"], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    assert_eq!(
        json(&out),
        json!({"started": ["mail-shop"], "stopped": [], "changed": []})
    );
    let status = d.client().call(StatusRequest {}).unwrap();
    assert!(status.accounts[1].vouches, "{status:?}");
    let attention = d.client().call(AttentionRequest {}).unwrap();
    assert!(attention.items.is_empty(), "{attention:?}");
}

#[test]
fn an_account_that_does_not_open_after_a_restore_stays_declared() {
    let d = started();
    let copies = tempfile::tempdir().unwrap();
    let dir = copies.path().to_str().unwrap();
    let out = d.akoe(&["backup", dir], None).unwrap();
    assert_eq!(ran(&out).0, 0, "{out:?}");
    std::fs::remove_dir_all(copies.path().join("mail-me")).unwrap();
    let _undo = break_store(&d);
    let (code, _, err) = ran(&d.akoe(&["restore", dir], None).unwrap());
    assert_eq!(code, 70, "{err}");
    assert!(err.contains("mail-shop: the store at"), "{err}");
    still_declared(&d);
}

/// What `attention` answers now.
fn attention(d: &Akoed) -> AttentionAnswer {
    d.client().call(AttentionRequest {}).unwrap()
}

/// When `account`'s item began, where one is listed.
fn since(a: &AttentionAnswer, account: &str) -> Option<Timestamp> {
    let item = a.items.iter().find(|i| i.account.as_str() == account);
    item.map(|i| i.since)
}

/// `akoe reload`'s exit code.
fn reload(d: &Akoed) -> i32 {
    ran(&d.akoe(&["reload"], None).unwrap()).0
}

#[test]
fn an_unopened_account_keeps_its_time_through_failed_reloads_and_its_leaving_moves_it_on() {
    // §AR-rpc.2.4: the list's time moves only when an item joins or leaves, and forward.
    let mut d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("mail-me", MAIL_ME), ("mail-shop", &shop("INBOX"))])
        .unwrap();
    d.fake("mail-me").unwrap();
    d.fake("mail-shop").unwrap();
    seed_gap(&d);
    d.start().unwrap();
    let undo = break_store(&d);
    d.write_config(
        MAIN,
        &[("mail-me", MAIL_ME), ("mail-shop", &shop("Orders"))],
    )
    .unwrap();
    assert_eq!(reload(&d), 70);
    let joined = attention(&d);
    let began = since(&joined, "mail-shop").expect("listed");
    assert_eq!(joined.changed_at, Some(began), "the item joined");
    // It does not open again: nothing joins or leaves.
    assert_eq!(reload(&d), 70);
    let again = attention(&d);
    assert_eq!(since(&again, "mail-shop"), Some(began));
    assert_eq!(again.changed_at, joined.changed_at, "nothing new");
    // It opens: its item leaves, and the time moves on, never back to the gap's.
    undo();
    assert_eq!(reload(&d), 0);
    let left = attention(&d);
    assert_eq!(left.items.len(), 1, "mail-me's gap: {left:?}");
    assert!(left.changed_at > joined.changed_at, "{left:?}");
}

#[test]
fn an_account_dropped_with_items_moves_the_time_on_and_one_without_leaves_it() {
    // §AR-rpc.2.4: a dropped account's items leave the list; an account with none moves nothing.
    let three = "accounts = [\"mail-me\", \"mail-shop\", \"mail-new\"]\n\n\
                 [identities]\nmail = [\"owner@example.org\"]\n";
    let mut d = Akoed::new().expect("the test binaries are built");
    let new = shop("INBOX").replace("shop", "new");
    let (me, shop) = (("mail-me", MAIL_ME), ("mail-shop", shop("INBOX")));
    d.write_config(three, &[me, (shop.0, &shop.1), ("mail-new", &new)])
        .unwrap();
    for a in ["mail-me", "mail-shop", "mail-new"] {
        d.fake(a).unwrap();
    }
    seed_gap(&d);
    // mail-shop's gap was found the day before mail-me's.
    let mut store = Store::open(&d.store_path("mail-shop")).unwrap();
    let tx = store.begin().unwrap();
    let interval = Interval {
        from: "2026-11-30T08:00:00Z".parse().unwrap(),
        to: "2026-11-30T11:00:00Z".parse().unwrap(),
    };
    tx.add_gap(interval, "2026-11-30T11:05:00Z".parse().unwrap())
        .unwrap();
    tx.commit().unwrap();
    drop(store);
    d.start().unwrap();
    let before = attention(&d);
    assert_eq!(before.items.len(), 2, "{before:?}");
    d.write_config(MAIN, &[me, (shop.0, &shop.1)]).unwrap();
    assert_eq!(reload(&d), 0);
    assert_eq!(attention(&d).changed_at, before.changed_at, "nothing left");
    let only_shop = "accounts = [\"mail-shop\"]\n\n[identities]\nmail = [\"owner@example.org\"]\n";
    d.write_config(only_shop, &[(shop.0, &shop.1)]).unwrap();
    assert_eq!(reload(&d), 0);
    let after = attention(&d);
    assert_eq!(after.items.len(), 1, "mail-shop's gap: {after:?}");
    assert!(after.changed_at > before.changed_at, "{after:?}");
}

#[test]
fn an_account_added_back_with_items_moves_the_time_on() {
    // §AR-rpc.2.4: its items join the list again, though the record's times are older
    // than the moment they left, which the person may already have read.
    let mut d = Akoed::new().expect("the test binaries are built");
    let (me, shop) = (("mail-me", MAIL_ME), ("mail-shop", shop("INBOX")));
    d.write_config(MAIN, &[me, (shop.0, &shop.1)]).unwrap();
    d.fake("mail-me").unwrap();
    d.fake("mail-shop").unwrap();
    seed_gap(&d);
    let mut store = Store::open(&d.store_path("mail-shop")).unwrap();
    let tx = store.begin().unwrap();
    let interval = Interval {
        from: "2026-11-30T08:00:00Z".parse().unwrap(),
        to: "2026-11-30T11:00:00Z".parse().unwrap(),
    };
    tx.add_gap(interval, "2026-11-30T11:05:00Z".parse().unwrap())
        .unwrap();
    tx.commit().unwrap();
    drop(store);
    d.start().unwrap();
    let only_me = "accounts = [\"mail-me\"]\n\n[identities]\nmail = [\"owner@example.org\"]\n";
    d.write_config(only_me, &[me]).unwrap();
    assert_eq!(reload(&d), 0);
    let dropped = attention(&d);
    assert_eq!(dropped.items.len(), 1, "mail-me's gap: {dropped:?}");
    d.write_config(MAIN, &[me, (shop.0, &shop.1)]).unwrap();
    assert_eq!(reload(&d), 0);
    let back = attention(&d);
    assert_eq!(back.items.len(), 2, "{back:?}");
    assert!(back.changed_at > dropped.changed_at, "{back:?}");
}
