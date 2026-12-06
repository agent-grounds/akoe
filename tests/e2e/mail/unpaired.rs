//! A mail account whose secret file is missing is not paired: its source
//! fails with `cannot vouch: not paired: no secret`, `akoe status` gives that
//! as why it does not vouch, and `akoed` starts all the same, with every other
//! account (§FS-privacy.1.1, §FS-record.1.2.1, §FS-interfaces.7.1).
//!
//! A `ca_file` that holds no certificate leaves the account without its
//! adapter the same way, naming it (§FS-privacy.1.1).
//!
//! `mail-me` declares its scope, so the failure is the missing secret's and
//! not a missing source's. `mail-biz` is paired and logs in to the same
//! server as the owner, so the same `akoed` has an account that reads.

use akoe_testkit::ImapConfig;
use akoe_testkit::ephor::source_block;
use serde_json::{Value, json};

use super::world::{ALL_DELIVERED, SUPPLIER, World, find, to_owner, words};

/// `akoe.toml`: `mail-me`, never paired, then `mail-biz`, paired.
const BOTH: &str = r#"accounts = ["mail-me", "mail-biz"]

[identities]
mail = ["owner@example.org", "sourcing@example.com"]
"#;

/// The line every read of `mail-me` fails with (§FS-record.1.2.1).
const NOT_PAIRED: &str = "mail-me: cannot vouch: not paired: no secret";

/// `account`'s entry in `akoe status`.
fn status_of<'a>(status: &'a Value, account: &str) -> &'a Value {
    status["accounts"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["account"] == account))
        .unwrap_or_else(|| panic!("no {account} in {status:#}"))
}

#[test]
fn an_unpaired_account_cannot_vouch_and_akoed_serves_the_paired_one() {
    // §FS-privacy.1.1: "its sources fail with `cannot vouch: not paired: no secret`".
    let mut w = World::unpaired(ImapConfig::default(), ALL_DELIVERED);
    let me = w.account_file(ALL_DELIVERED);
    let biz = me
        .replace(
            "address = \"owner@example.org\"",
            "address = \"sourcing@example.com\"\nlogin = \"owner@example.org\"",
        )
        .replace("provider = \"mail-me\"", "provider = \"mail-biz\"");
    w.d.write_config(BOTH, &[("mail-me", &me), ("mail-biz", &biz)])
        .unwrap();
    w.pair("mail-biz");
    assert!(!w.d.secrets_dir("mail-me").join("secret").exists());
    let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
    w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
    w.d.start().unwrap();

    // §FS-record.1.2.1: the source fails, after the account's name, exit 1.
    assert_eq!(w.messages(), Err((1, NOT_PAIRED.to_owned())));

    // §FS-interfaces.7.1: `akoe status` says why not, `not paired: no secret`.
    let status = w.akoe_json(&["status"]);
    let me = status_of(&status, "mail-me");
    assert_eq!(
        (&me["vouches"], &me["why_not"]),
        (&json!(false), &json!("not paired: no secret")),
        "{status:#}"
    );
    let paired = status_of(&status, "mail-biz");
    assert_eq!(paired["vouches"], true, "{status:#}");
    assert!(paired.get("why_not").is_none(), "{status:#}");

    // §FS-privacy.1.1: "akoed starts all the same, with every other account".
    let block = source_block("mail-biz", "akoe-forge", "mail-biz", "all", 60);
    let read = w
        .messages_of(&block)
        .unwrap_or_else(|(c, e)| panic!("mail-biz failed ({c}): {e}"));
    assert_eq!(words(find(&read, "k1")), ["How many?"]);
    // mail-biz's read leaves mail-me as unpaired as it was.
    assert_eq!(w.messages(), Err((1, NOT_PAIRED.to_owned())));
}

#[test]
fn a_ca_file_with_no_certificate_leaves_the_account_without_its_adapter() {
    // §FS-privacy.1.1: "A `ca_file` that holds no certificate leaves the account without its
    // adapter, `ca_file holds no certificate`", never trusting the Mozilla roots alone.
    let key_only = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";
    for held in ["", key_only] {
        let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
        let none = w.d.home().join("none.pem");
        std::fs::write(&none, held).unwrap();
        let ca = w.d.home().join("ca.pem");
        let biz = w
            .account_file(ALL_DELIVERED)
            .replace(
                "address = \"owner@example.org\"",
                "address = \"sourcing@example.com\"\nlogin = \"owner@example.org\"",
            )
            .replace("provider = \"mail-me\"", "provider = \"mail-biz\"");
        let me = w.account_file(ALL_DELIVERED).replace(
            &format!("ca_file = {:?}", ca.to_str().unwrap()),
            &format!("ca_file = {:?}", none.to_str().unwrap()),
        );
        assert_ne!(me, w.account_file(ALL_DELIVERED), "mail-me names none.pem");
        w.d.write_config(BOTH, &[("mail-me", &me), ("mail-biz", &biz)])
            .unwrap();
        w.pair("mail-biz");
        let question = to_owner("<a1@supplier.example.org>", SUPPLIER, "Crates", "How many?");
        w.deliver("INBOX", &question, "2026-12-01T09:00:00Z");
        w.d.start().unwrap();
        let why = "ca_file holds no certificate";
        assert_eq!(
            w.messages(),
            Err((1, format!("mail-me: cannot vouch: {why}"))),
            "{held:?}"
        );
        let status = w.akoe_json(&["status"]);
        let me = status_of(&status, "mail-me");
        assert_eq!(
            (&me["vouches"], &me["why_not"]),
            (&json!(false), &json!(why)),
            "{status:#}"
        );
        let block = source_block("mail-biz", "akoe-forge", "mail-biz", "all", 60);
        let read = w
            .messages_of(&block)
            .unwrap_or_else(|(c, e)| panic!("mail-biz failed ({c}): {e}"));
        assert_eq!(words(find(&read, "k1")), ["How many?"]);
    }
}
