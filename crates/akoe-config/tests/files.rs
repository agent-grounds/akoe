//! The configuration on disk under an injected home (§FS-privacy.2.1): what
//! is read, what is ignored, and an account written back as `akoe pair`
//! records the confirmed scope (§FS-record.7, §FS-record.7.2, §AR-rpc.2).

mod common;

use std::path::Path;

use akoe_config::activation::mail_offers;
use akoe_config::{Config, Layout, fixture};
use akoe_model::scope::{LabelSelection, MailScope, NetworkScope, ScopeVersion};
use akoe_model::{Scope, ScopeName};

fn home() -> (tempfile::TempDir, Layout) {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    (dir, layout)
}

#[test]
fn the_fixture_loads_from_disk_as_from_its_texts() {
    let (_dir, layout) = home();
    let written = fixture::write_ten_sources(&layout).unwrap();
    assert_eq!(written.len(), 7);
    // An editor's leftovers and a half-written file are not configuration.
    let cfg = layout.config_dir();
    std::fs::write(cfg.join(".mail-me.toml.tmp"), "garbage = [").unwrap();
    std::fs::write(cfg.join("mail-me.toml~"), "garbage = [").unwrap();
    std::fs::create_dir(cfg.join("old")).unwrap();
    let from_disk = Config::load(&layout).unwrap();
    let from_texts = Config::from_texts(
        &layout.config_dir(),
        Some(fixture::MAIN),
        &fixture::ACCOUNTS,
    )
    .unwrap();
    assert_eq!(from_disk, from_texts);
    assert_eq!(from_disk.accounts.len(), 6);
}

#[test]
fn no_configuration_is_no_account() {
    // §FS-privacy.2.1.1: a missing directory, or one with no files, is an empty configuration.
    let (_dir, layout) = home();
    assert_eq!(Config::load(&layout).unwrap(), Config::empty());
    std::fs::create_dir_all(layout.config_dir()).unwrap();
    assert_eq!(Config::load(&layout).unwrap(), Config::empty());
    std::fs::write(layout.main_file(), "accounts = []\n").unwrap();
    let c = Config::load(&layout).unwrap();
    assert!(c.accounts.is_empty());
    assert!(c.proposal().sources.is_empty());
}

#[test]
fn every_toml_file_but_a_hidden_one_is_a_listed_account() {
    // §FS-privacy.2.1.1: hidden files and files not ending in `.toml` are ignored, every
    // other `.toml` file is a listed account, and `akoe` is no account's name.
    let (_dir, layout) = home();
    let cfg = layout.config_dir();
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(layout.main_file(), common::main_listing(&["mail-me"])).unwrap();
    std::fs::write(cfg.join("mail-me.toml"), fixture::MAIL_ME).unwrap();
    let other = fixture::MAIL_ME.replace("provider = \"mail-me\"", "provider = \"mail-x\"");
    std::fs::write(cfg.join(".mail-me.toml"), "garbage = [").unwrap();
    std::fs::write(cfg.join(".mail-x.toml"), &other).unwrap();
    std::fs::write(cfg.join("notes.txt"), "garbage = [").unwrap();
    std::fs::write(cfg.join("mail-x.toml.bak"), &other).unwrap();
    let c = Config::load(&layout).unwrap();
    let names: Vec<&str> = c.accounts.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["mail-me"]);
    // The same file, no longer hidden, is an account `akoe.toml` does not list.
    std::fs::write(cfg.join("mail-x.toml"), &other).unwrap();
    let e = Config::load(&layout).unwrap_err();
    assert_eq!(e.problems.len(), 1, "{e}");
    assert!(
        e.to_string().contains("mail-x.toml: not an account listed"),
        "{e}"
    );
    std::fs::remove_file(cfg.join("mail-x.toml")).unwrap();
    // `akoe.toml` is the main file, never an account's, so `akoe` cannot be listed.
    std::fs::write(
        layout.main_file(),
        common::main_listing(&["mail-me", "akoe"]),
    )
    .unwrap();
    let e = Config::load(&layout).unwrap_err();
    assert_eq!(e.problems.len(), 1, "{e}");
    assert!(e.names("akoe.toml", "accounts[1]"), "{e}");
    assert!(
        e.to_string().contains("`akoe` is the main file's name"),
        "{e}"
    );
}

#[test]
fn an_account_file_with_no_main_file_is_refused() {
    let (_dir, layout) = home();
    std::fs::create_dir_all(layout.config_dir()).unwrap();
    std::fs::write(layout.config_dir().join("mail-me.toml"), fixture::MAIL_ME).unwrap();
    let e = Config::load(&layout).unwrap_err();
    assert_eq!(e.problems.len(), 1);
    assert!(
        e.to_string()
            .contains("mail-me.toml: not an account listed"),
        "{e}"
    );
}

#[test]
fn every_account_written_back_loads_the_same() {
    // The fixed layout `akoed` writes is the one the loader reads.
    let (_dir, layout) = home();
    let c = Config::from_texts(Path::new("/x"), Some(fixture::MAIN), &fixture::ACCOUNTS).unwrap();
    std::fs::create_dir_all(layout.config_dir()).unwrap();
    std::fs::write(layout.main_file(), fixture::MAIN).unwrap();
    for a in &c.accounts {
        layout.write_account(a).unwrap();
    }
    assert_eq!(Config::load(&layout).unwrap().accounts, c.accounts);
}

#[test]
fn a_full_mail_account_round_trips() {
    let file = r#"network = "mail"
ownership = "organization"
identity = "sourcing@example.org"
replies = false
senders = ["crop-warden"]
quota = "1 GiB"
quota_warning = "512 MiB"
expiry_warning_days = 7
timeout_seconds = 90

[mail]
address = "Sourcing@Example.org"
login = "sourcing"
auth = "oauth"
imap = { host = "imap.example.org", port = 143 }
smtp = { host = "smtp.example.org", port = 587 }
ca_file = "/etc/akoe/test-ca.pem"

[[scope]]
provider = "mail-sourcing-direct"
name = "direct"
start_date = 2026-11-05
folders = ["INBOX", "Suppliers/Café"]
sent = "Sent"
archive = "Archive"
selection = "filtered"
excluded_senders = ["bot@example.com"]
labels = "none"

[[scope]]
provider = "mail-sourcing-rooms"
name = "rooms"
project = "crop-warden"
folders = ["INBOX"]
selection = "all-delivered"
labels = ["suppliers", "a \"quoted\" label"]
"#;
    let main = common::main_listing(&["mail-sourcing"]);
    let c = common::load(&main, &[("mail-sourcing", file)]);
    let a = &c.accounts[0];
    let m = a.mail.as_ref().unwrap();
    assert_eq!(m.address, "sourcing@example.org");
    assert_eq!(m.imap.tls, akoe_config::Tls::StartTls);
    assert_eq!(m.smtp.as_ref().unwrap().tls, akoe_config::Tls::StartTls);
    assert_eq!(a.quota.unwrap().warning, Some(512 << 20));
    assert_eq!(a.block_timeout_seconds(), 90);
    let again = common::load(&main, &[("mail-sourcing", &a.to_toml())]);
    assert_eq!(again, c);
}

#[test]
fn a_declared_account_prints_nothing_until_the_person_confirms() {
    // §FS-record.7: no choice takes effect until the person confirms it; the activation
    // offers the filtered scope first (§FS-record.7.2), and `akoed` writes the answer.
    let (_dir, layout) = home();
    std::fs::create_dir_all(layout.config_dir()).unwrap();
    std::fs::write(layout.main_file(), common::main_listing(&["mail-small"])).unwrap();
    let declared = "network = \"mail\"\n\n[mail]\naddress = \"owner@example.org\"\n\
                    imap = { host = \"imap.example.org\" }\n";
    std::fs::write(layout.config_dir().join("mail-small.toml"), declared).unwrap();
    let c = Config::load(&layout).unwrap();
    assert!(c.proposal().sources.is_empty());

    let [filtered, _all] = mail_offers("2026-12-05".parse().unwrap());
    let scope = Scope {
        name: ScopeName::all(),
        version: ScopeVersion(0),
        start_date: filtered.start_date,
        owner: Vec::new(),
        network: NetworkScope::Mail(MailScope {
            folders: vec!["INBOX".into()],
            sent: Some("Sent".into()),
            archive: None,
            selection: filtered.selection,
            excluded_senders: Vec::new(),
            labels: LabelSelection::Any,
        }),
    };
    let mut a = c.accounts[0].clone();
    let identity = "owner@example.org".parse().unwrap();
    a.activate(identity, "mail-small".parse().unwrap(), None, scope);
    layout.write_account(&a).unwrap();
    let c = Config::load(&layout).unwrap();
    let a = &c.accounts[0];
    assert_eq!(a.identity.as_ref().unwrap().as_str(), "owner@example.org");
    assert_eq!(
        a.sources[0].scope.start_date,
        Some("2026-11-05".parse().unwrap())
    );
    assert_ne!(a.sources[0].scope.version, ScopeVersion(0));
    let blocks = c.proposal().sources_json();
    assert_eq!(blocks[0]["provider"], "mail-small");
    assert_eq!(blocks[0]["scope"], "all");
}
