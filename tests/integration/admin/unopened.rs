//! An account whose store does not open again at a `reload` or a `restore`:
//! the command answers it as a defect naming it, and the account stays in the
//! configuration as not open until a later `reload` opens it, so no request,
//! status, configuration view, attention list or backup leaves it out
//! (§AR-overview.5.1, §AR-rpc.2.4).

use akoe_rpc::answer_read::AttentionWhat;
use akoe_rpc::request::{AttentionRequest, MessagesRequest, StatusRequest};
use akoe_rpc::{ClientError, ErrorCode};
use akoe_testkit::Akoed;
use serde_json::json;

use super::{MAIL_ME, json, ran};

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
                ErrorCode::CannotVouch,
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
