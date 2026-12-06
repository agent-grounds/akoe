//! `pair` through `akoed` and `akoe` for a mail account: the app password
//! asked without echo and checked over TLS with the server's certificate
//! verified, the folders and the two scopes offered, and nothing written
//! before the person confirms, and the account read on the adapter pairing
//! fitted (§AR-rpc.1.1, §AR-rpc.2, §AR-networks.4).
//!
//! The server is the test kit's IMAP peer on the loopback address, served
//! through [`Served`] with a certificate from a test CA the account's
//! `ca_file` trusts.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use akoe_rpc::request::{MessagesRequest, StatusRequest};
use akoe_testkit::{Akoed, ImapConfig, Served, SmtpConfig, TestCa};
use serde_json::json;

use super::ran;

const MAIN: &str = r#"accounts = ["mail-small"]

[identities]
mail = ["owner@example.org"]
"#;

/// Peers whose IMAP server holds INBOX, Sent, Archive and Junk, with a
/// certificate from their own test CA.
fn server() -> Served {
    let peers = Served::start(ImapConfig::default(), SmtpConfig::default());
    for (n, folder) in ["INBOX", "Sent", "Archive", "Junk"].into_iter().enumerate() {
        peers.imap.create(folder, n as u32 + 1);
    }
    peers
}

/// `mail-small`, declared with no scope, trusting `trusted`'s root.
fn declared(peers: &Served, trusted: &TestCa) -> Akoed {
    let d = Akoed::new().expect("the test binaries are built");
    let ca = d.home().join("ca.pem");
    fs::write(&ca, trusted.root_pem()).unwrap();
    let account = format!(
        "network = \"mail\"\n\n[mail]\naddress = \"owner@example.org\"\n\
         imap = {{ host = \"127.0.0.1\", port = {}, tls = \"implicit\" }}\nca_file = {:?}\n",
        peers.imap.port(),
        ca.to_str().unwrap()
    );
    d.write_config(MAIN, &[("mail-small", &account)]).unwrap();
    d
}

fn account_file(d: &Akoed) -> String {
    fs::read_to_string(d.config_dir().join("mail-small.toml")).unwrap()
}

fn secret(d: &Akoed) -> PathBuf {
    d.secrets_dir("mail-small").join("secret")
}

/// What `akoe pair mail-small` printed for `typed`.
fn pair(d: &Akoed, typed: &str) -> (i32, String, String) {
    ran(&d.akoe(&["pair", "mail-small"], Some(typed)).unwrap())
}

#[test]
fn a_confirmed_pairing_writes_the_scope_the_identity_and_the_secret() {
    let peers = server();
    let mut d = declared(&peers, &peers.ca);
    d.start().unwrap();
    let status = d.client().call(StatusRequest {}).unwrap();
    assert!(!status.accounts[0].vouches, "not paired yet");
    // The provider, the password, the folders, Sent, archive, the scope, yes.
    let typed = "mail-small\napp-password\n\n\n\n2\ny\n";
    let (code, out, err) = pair(&d, typed);
    assert_eq!(code, 0, "{err}");
    let answer: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(answer["identity"], "owner@example.org");
    let mail = &answer["scope"]["network"];
    assert_eq!(mail["folders"], json!(["INBOX"]));
    assert_eq!(
        (&mail["sent"], &mail["archive"]),
        (&json!("Sent"), &json!("Archive"))
    );
    assert_eq!(mail["selection"], "all-delivered");
    // Each choice was offered with what it leaves out.
    assert!(err.contains("Choose the folders to read"), "{err}");
    assert!(err.contains("leaves out a first Bcc-only invoice"), "{err}");
    assert!(
        err.contains("It leaves out: the folders not read: Junk"),
        "{err}"
    );
    let file = account_file(&d);
    for line in [
        "identity = \"owner@example.org\"",
        "provider = \"mail-small\"",
        "selection = \"all-delivered\"",
    ] {
        assert!(file.contains(line), "{line} in {file}");
    }
    assert_eq!(fs::read_to_string(secret(&d)).unwrap(), "app-password\n");
    let mode = fs::metadata(secret(&d)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    // The account reads from now on, on the actor it had.
    let status = d.client().call(StatusRequest {}).unwrap();
    assert!(status.accounts[0].vouches, "{:?}", status.accounts[0]);
    // The login went over TLS, and the check opened no folder.
    let log = peers.imap.log().lines();
    assert!(log.iter().any(|l| l.starts_with("LOGIN")), "{log:?}");
    assert!(log.iter().any(|l| l.starts_with("LIST")), "{log:?}");
    assert!(
        !log.iter()
            .any(|l| l.starts_with("SELECT") || l.starts_with("EXAMINE"))
    );
    // The read path runs on the adapter pairing fitted, over the same server.
    let read = d.client().call(MessagesRequest {
        account: "mail-small".parse().unwrap(),
        scope: "all".parse().unwrap(),
    });
    assert!(read.is_ok_and(|a| a.units.is_empty()));
    let log = peers.imap.log().lines();
    assert!(log.iter().any(|l| l.starts_with("EXAMINE")), "{log:?}");
    // Paired again: the provider is kept and not asked; the choices are preselected.
    let (code, out, err) = pair(&d, "app-password\n\n\n\n\ny\n");
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("provider name"), "{err}");
    let again: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(again["scope"]["network"], answer["scope"]["network"]);
    d.stop().unwrap();
    let log = d.log();
    assert!(!log.contains("app-password"), "no secret in the log: {log}");
    assert!(log.contains("paired account=mail-small"), "{log}");
}

#[test]
fn a_certificate_that_does_not_verify_is_refused_before_the_password() {
    let (peers, stranger) = (server(), TestCa::new());
    let mut d = declared(&peers, &stranger);
    d.start().unwrap();
    let before = account_file(&d);
    let (code, _, err) = pair(&d, "mail-small\napp-password\n");
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("certificate did not verify"), "{err}");
    assert!(err.contains("the password was not sent"), "{err}");
    let log = peers.imap.log().lines();
    assert!(log.iter().all(|l| !l.starts_with("LOGIN")), "{log:?}");
    assert_eq!(account_file(&d), before);
    assert!(!secret(&d).exists());
}

#[test]
fn a_refused_login_or_a_no_writes_nothing() {
    let peers = server();
    let mut d = declared(&peers, &peers.ca);
    d.start().unwrap();
    let before = account_file(&d);
    let (code, _, err) = pair(&d, "mail-small\nnot-the-password\n");
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("refused the login"), "{err}");
    let (code, _, err) = pair(&d, "mail-small\napp-password\n\n\n\n\nn\n");
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("not confirmed; nothing written"), "{err}");
    // A pairing fed no input confirms nothing (§FS-privacy.1.2).
    let (code, _, _) = pair(&d, "mail-small\napp-password\n");
    assert_eq!(code, 2);
    assert_eq!(account_file(&d), before);
    assert!(!secret(&d).exists());
}

#[test]
fn a_store_holding_another_identity_is_refused_before_anything_is_written() {
    // §AR-store.2.2: a different identity changes nothing in the store, and this build
    // starts no new namespace; §FS-privacy.1.2: refused before anything is written.
    let peers = server();
    let mut d = declared(&peers, &peers.ca);
    d.start().unwrap();
    let (code, _, err) = pair(&d, "mail-small\napp-password\n\n\n\n2\ny\n");
    assert_eq!(code, 0, "{err}");
    let paired = account_file(&d);
    // The owner points the account at another mailbox, which logs in as before.
    let other = paired.replace(
        "address = \"owner@example.org\"",
        "address = \"other@example.org\"\nlogin = \"owner@example.org\"",
    );
    assert_ne!(other, paired);
    fs::write(d.config_dir().join("mail-small.toml"), &other).unwrap();
    // A marker, so a secret written again would show.
    fs::write(secret(&d), "the first secret\n").unwrap();
    let (code, _, err) = pair(&d, "app-password\n\n\n\n\ny\n");
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains(
            "this account's record belongs to another identity, and a new namespace for this \
             one is not in this build; nothing written"
        ),
        "{err}"
    );
    assert!(
        !err.contains("Choose the folders"),
        "refused before the choices: {err}"
    );
    assert_eq!(account_file(&d), other);
    assert_eq!(
        fs::read_to_string(secret(&d)).unwrap(),
        "the first secret\n"
    );
    // The store still holds the first identity: pairing it again is the same one.
    fs::write(d.config_dir().join("mail-small.toml"), &paired).unwrap();
    let (code, _, err) = pair(&d, "app-password\n\n\n\n\ny\n");
    assert_eq!(code, 0, "{err}");
}

#[test]
fn a_mail_account_split_into_scopes_is_refused_before_anything_is_written() {
    // §AR-rpc.1.1: nothing is written; §FS-privacy.1.2: a split account is not in this build.
    let peers = server();
    let mut d = declared(&peers, &peers.ca);
    let split = account_file(&d).replace(
        "network = \"mail\"\n",
        "network = \"mail\"\nidentity = \"owner@example.org\"\n",
    ) + "\n[[scope]]\nprovider = \"mail-small\"\nname = \"all\"\nfolders = [\"INBOX\"]\n\
           sent = \"Sent\"\nselection = \"all-delivered\"\nlabels = \"none\"\n\n\
           [[scope]]\nprovider = \"mail-small-rooms\"\nname = \"rooms\"\n\
           folders = [\"INBOX\"]\nsent = \"Sent\"\nselection = \"all-delivered\"\n\
           labels = [\"suppliers\"]\n";
    d.write_config(MAIN, &[("mail-small", &split)]).unwrap();
    d.start().unwrap();
    let (code, _, err) = pair(&d, "app-password\n\n\n\n\ny\n");
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains(
            "pairing a mail account split into scopes is not in this build; nothing written"
        ),
        "{err}"
    );
    assert!(
        !err.contains("App password"),
        "refused before the password: {err}"
    );
    assert_eq!(account_file(&d), split);
    assert!(!secret(&d).exists());
    assert!(peers.imap.log().lines().is_empty(), "no login was tried");
}

#[test]
fn a_first_provider_name_must_be_valid_and_no_other_sources() {
    // §AR-rpc.1.1: a refusal on the way writes nothing; §FS-privacy.1.2: the name
    // typed must be a valid one, and one no other source uses.
    let peers = server();
    let mut d = declared(&peers, &peers.ca);
    let small = account_file(&d);
    let big = "network = \"mail\"\nidentity = \"sourcing@example.com\"\n\n[mail]\n\
               address = \"sourcing@example.com\"\nimap = { host = \"imap.example.com\" }\n\n\
               [[scope]]\nprovider = \"mail-big\"\nfolders = [\"INBOX\"]\nsent = \"Sent\"\n\
               selection = \"all-delivered\"\n";
    let main = "accounts = [\"mail-small\", \"mail-big\"]\n\n[identities]\n\
                mail = [\"owner@example.org\"]\n";
    d.write_config(main, &[("mail-small", &small), ("mail-big", big)])
        .unwrap();
    d.start().unwrap();
    for (typed, why) in [
        (
            "Mail Small!",
            "\"Mail Small!\" is not a provider name; nothing written",
        ),
        (
            "mail-big",
            "mail-big is already another source's provider; nothing written",
        ),
    ] {
        let (code, _, err) = pair(&d, &format!("{typed}\napp-password\n\n\n\n\ny\n"));
        assert_eq!(code, 2, "{typed}: {err}");
        assert!(err.contains(why), "{typed}: {err}");
        assert!(
            !err.contains("App password"),
            "refused before the password: {err}"
        );
    }
    assert_eq!(account_file(&d), small);
    assert!(!secret(&d).exists());
    assert!(peers.imap.log().lines().is_empty(), "no login was tried");
}

#[test]
fn oauth_and_chat_pairing_are_not_in_this_build() {
    let mut d = Akoed::new().expect("the test binaries are built");
    let oauth = "network = \"mail\"\n\n[mail]\naddress = \"owner@example.org\"\n\
                 auth = \"oauth\"\nimap = { host = \"imap.example.org\" }\n";
    let main = "accounts = [\"mail-me\", \"wa-me\"]\n";
    d.write_config(
        main,
        &[("mail-me", oauth), ("wa-me", "network = \"whatsapp\"\n")],
    )
    .unwrap();
    d.start().unwrap();
    for account in ["mail-me", "wa-me"] {
        let (code, _, err) = ran(&d.akoe(&["pair", account], Some("")).unwrap());
        assert_eq!(code, 2, "{err}");
        assert!(
            err.contains("is not in this build; nothing written"),
            "{err}"
        );
    }
    let (code, _, err) = ran(&d.akoe(&["pair", "mail-nobody"], Some("")).unwrap());
    assert_eq!(code, 5, "{err}");
}
