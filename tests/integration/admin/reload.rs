//! `reload` through `akoed`: the accounts a changed configuration adds are
//! started, the ones it drops stopped and the ones whose file changed
//! restarted, and every other account's actor runs on; a configuration that
//! does not load changes nothing (§AR-rpc.2, §AR-overview.3, §AR-overview.5).

use akoe_rpc::request::StatusRequest;
use akoe_testkit::Akoed;
use serde_json::json;

use super::{MAIL_ME, json, lines, ran};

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
