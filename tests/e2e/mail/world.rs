//! The world every mail test runs in: the built `akoed` with the real mail
//! adapter, `akoe-net-mail`, against the test kit's scripted IMAP and SMTP
//! servers, driven only through `akoe-forge` with ephor's exact requests and
//! through `akoe` (§FS-interfaces.1.1, §FS-interfaces.4).
//!
//! The synthetic account `mail-me` is `owner@example.org`. Its server holds
//! INBOX, Archive and Sent; the account trusts the servers' test CA through
//! `ca_file` and is paired by its secret file, as `akoe pair` leaves it. Every
//! answer `akoe-forge` prints is held to ephor's vendored schema. Fixtures
//! use example.org and example.com, and the people are Ana, Bo and Cy
//! (§FS-privacy.3).

use std::process::{Command, Output};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use akoe_model::Timestamp;

use akoe_rpc::AKOE_SOCKET_DIR;
use akoe_testkit::akoed::HOME_ENV;
use akoe_testkit::ephor::{self, source_block};
use akoe_testkit::ephor_schema::EphorSchemas;
use akoe_testkit::{Akoed, ImapConfig, Mail, Served, SmtpConfig};
use serde_json::{Value, json};

/// The owner's address.
pub const OWNER: &str = "owner@example.org";

/// The supplier every fixture thread hears from.
pub const SUPPLIER: &str = "orders@supplier.example.org";

/// `akoe.toml`: one mail account, the owner's one identity.
pub const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org"]
"#;

/// The scope of the synthetic proof: all delivered mail plus Sent, with an
/// archive folder (§FS-record.7.2).
pub const ALL_DELIVERED: &str = r#"folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#;

/// What `akoe-forge messages` says for `mail-me` while its file declares no
/// scope: the block names a source the account does not have yet
/// (§FS-record.7.3, §FS-interfaces.1.1.1).
pub const NO_SOURCE: &str = "mail-me: failed: no such source: mail-me all";

/// The source block ephor holds for `mail-me`, as `akoe config sources`
/// proposes it.
pub fn block() -> Value {
    source_block("mail-me", "akoe-forge", "mail-me", "all", 60)
}

/// One mail world: the daemon, its peers and ephor's schemas.
pub struct World {
    /// The daemon.
    pub d: Akoed,
    /// The scripted IMAP and SMTP servers.
    pub peers: Served,
    schemas: EphorSchemas,
}

impl World {
    /// `mail-me` reading `scope`, the `[[scope]]` table's keys after its
    /// provider, on peers set up by `imap`, paired; not yet started.
    pub fn with(imap: ImapConfig, scope: &str) -> Self {
        let w = Self::unpaired(imap, scope);
        w.pair("mail-me");
        w
    }

    /// `mail-me` reading `scope` on peers set up by `imap`, with no secret
    /// file, so not paired (§FS-privacy.1.1); not yet started.
    pub fn unpaired(imap: ImapConfig, scope: &str) -> Self {
        let w = Self::peers(imap);
        w.configure(scope);
        w
    }

    /// Writes `account`'s secret file, the peers' app password, as
    /// `akoe pair` leaves it.
    pub fn pair(&self, account: &str) {
        let secrets = self.d.secrets_dir(account);
        std::fs::create_dir_all(&secrets).unwrap();
        std::fs::write(secrets.join("secret"), "app-password\n").unwrap();
    }

    /// `mail-me` declared with no scope and not paired, started: it reads
    /// nothing until `akoe pair` (§FS-record.7.3).
    pub fn declared() -> Self {
        let mut w = Self::peers(ImapConfig::default());
        w.d.write_config(MAIN, &[("mail-me", &w.declared_file())])
            .unwrap();
        w.d.start().unwrap();
        w
    }

    fn peers(imap: ImapConfig) -> Self {
        Self::peers_with(imap, SmtpConfig::default())
    }

    fn peers_with(imap: ImapConfig, smtp: SmtpConfig) -> Self {
        let peers = Served::start(imap, smtp);
        for (folder, validity) in [("INBOX", 7), ("Archive", 8), ("Sent", 9)] {
            peers.imap.create(folder, validity);
        }
        let d = Akoed::new().expect("the test binaries are built");
        let ca = d.home().join("ca.pem");
        std::fs::write(&ca, peers.ca.root_pem()).unwrap();
        Self {
            d,
            peers,
            schemas: EphorSchemas::load(),
        }
    }

    /// `mail-me` reading all delivered mail plus Sent, started.
    pub fn started() -> Self {
        let mut w = Self::with(ImapConfig::default(), ALL_DELIVERED);
        w.d.start().unwrap();
        w
    }

    /// `mail-me` reading all delivered mail plus Sent, its SMTP server set
    /// up by `smtp`, paired and started.
    pub fn started_with(smtp: SmtpConfig) -> Self {
        let mut w = Self::peers_with(ImapConfig::default(), smtp);
        w.configure(ALL_DELIVERED);
        w.pair("mail-me");
        w.d.start().unwrap();
        w
    }

    /// The account file with no scope: the account and its servers.
    pub fn declared_file(&self) -> String {
        format!(
            "network = \"mail\"\nsenders = [\"crop-warden\"]\n\n[mail]\naddress = \"{OWNER}\"\n\
             imap = {{ host = \"127.0.0.1\", port = {}, tls = \"implicit\" }}\n\
             smtp = {{ host = \"127.0.0.1\", port = {}, tls = \"implicit\" }}\n\
             ca_file = {:?}\n",
            self.peers.imap.port(),
            self.peers.smtp.port(),
            self.d.home().join("ca.pem").to_str().unwrap(),
        )
    }

    /// The account file with `scope`.
    pub fn account_file(&self, scope: &str) -> String {
        format!(
            "{}\n[[scope]]\nprovider = \"mail-me\"\n{scope}",
            self.declared_file()
        )
    }

    /// Writes the configuration with `scope`.
    pub fn configure(&self, scope: &str) {
        self.configure_main(MAIN, scope);
    }

    /// Writes the configuration with `main` as `akoe.toml` and `scope`.
    pub fn configure_main(&self, main: &str, scope: &str) {
        self.d
            .write_config(main, &[("mail-me", &self.account_file(scope))])
            .unwrap();
    }

    /// Delivers `mail` into `folder`, received at `at`; answers its UID.
    pub fn deliver(&self, folder: &str, mail: &Mail, at: &str) -> u32 {
        self.peers.imap.deliver(folder, mail.build(), at)
    }

    /// `akoe-forge messages` as ephor runs it: the conversations, checked
    /// against `messages_response`, or the exit code and stderr line.
    pub fn messages(&self) -> Result<Vec<Value>, (i32, String)> {
        self.messages_of(&block())
    }

    /// `akoe-forge messages` for the source `block`, as [`World::messages`].
    pub fn messages_of(&self, block: &Value) -> Result<Vec<Value>, (i32, String)> {
        let request = ephor::messages(block, "");
        let out = self.d.forge(&["messages"], &request.to_string()).unwrap();
        if !out.status.success() {
            return Err((code(&out), stderr(&out)));
        }
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        self.schemas
            .check_forge("messages_response", &answer)
            .unwrap();
        Ok(answer.as_array().cloned().unwrap_or_default())
    }

    /// The conversations of a `messages` that must succeed.
    pub fn refresh(&self) -> Vec<Value> {
        self.messages()
            .unwrap_or_else(|(c, e)| panic!("messages failed ({c}): {e}"))
    }

    /// `akoe-forge reply` of `text` on `target`: exit and its typed answer,
    /// checked against `reply_response`.
    pub fn reply(&self, target: &Value, text: &str) -> (i32, Value) {
        let request = ephor::reply(&block(), "", target, text);
        let out = self.d.forge(&["reply"], &request.to_string()).unwrap();
        let answer: Value =
            serde_json::from_slice(&out.stdout).unwrap_or_else(|_| json!({"stderr": stderr(&out)}));
        if out.status.success() {
            self.schemas.check_forge("reply_response", &answer).unwrap();
        }
        (code(&out), answer)
    }

    /// `akoe-forge settle` of the reported id `id`: exit, stdout and stderr;
    /// an accepted answer is checked against `settle_response`.
    pub fn settle(&self, id: &str) -> (i32, String, String) {
        self.settle_in(&block(), id)
    }

    /// `akoe-forge settle` of `id` for the source `block`, as [`World::settle`].
    pub fn settle_in(&self, block: &Value, id: &str) -> (i32, String, String) {
        let request = ephor::settle(block, "", id);
        let out = self.d.forge(&["settle"], &request.to_string()).unwrap();
        if out.status.success() {
            let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
            self.schemas
                .check_forge("settle_response", &answer)
                .unwrap();
        }
        (code(&out), stdout(&out), stderr(&out))
    }

    /// `akoe` with `args`: exit, stdout and stderr.
    pub fn akoe(&self, args: &[&str]) -> (i32, String, String) {
        self.akoe_typed(args, None)
    }

    /// `akoe` with `args` and `typed` on stdin: exit, stdout and stderr.
    pub fn akoe_typed(&self, args: &[&str], typed: Option<&str>) -> (i32, String, String) {
        let out = self.d.akoe(args, typed).unwrap();
        (code(&out), stdout(&out), stderr(&out))
    }

    /// `akoe` with `args`, which must exit 0, its stdout as JSON.
    pub fn akoe_json(&self, args: &[&str]) -> Value {
        let (c, out, err) = self.akoe(args);
        assert_eq!(c, 0, "akoe {args:?}: {err}");
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("akoe {args:?} printed {out}"))
    }

    /// `akoe attention` as ephor's `custom-status` source runs it: the
    /// envelope it writes to `$EPHOR_ANSWER`, checked against ephor's answer
    /// schema (§FS-interfaces.8).
    pub fn attention(&self) -> Value {
        let file = self.d.home().join("attention.json");
        let out = Command::new(&self.d.binaries().akoe)
            .arg("attention")
            .env(AKOE_SOCKET_DIR, self.d.socket_dir().dir())
            .env(HOME_ENV, self.d.home())
            .env("EPHOR_ANSWER", &file)
            .output()
            .unwrap();
        assert!(out.status.success(), "akoe attention: {}", stderr(&out));
        let envelope: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        self.schemas.check_answer(&envelope).unwrap();
        envelope
    }

    /// `akoe send` on `mail-me` as crop-warden under `key`, with `extra`
    /// arguments such as `--to`: exit and its JSON, or its stderr.
    pub fn send(&self, key: &str, body: &str, extra: &[&str]) -> (i32, Value) {
        let file = self.d.home().join(format!("body-{key}.txt"));
        std::fs::write(&file, body).unwrap();
        let mut args = vec!["send", "--account", "mail-me", "--as", "crop-warden"];
        args.extend(["--key", key, "--body-file", file.to_str().unwrap()]);
        args.extend_from_slice(extra);
        let (c, out, err) = self.akoe(&args);
        let v = serde_json::from_str(&out).unwrap_or_else(|_| json!({"stderr": err}));
        (c, v)
    }
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).trim().to_owned()
}

/// The conversation reported as `id`.
pub fn find<'a>(conversations: &'a [Value], id: &str) -> &'a Value {
    conversations
        .iter()
        .find(|c| c["id"] == id)
        .unwrap_or_else(|| panic!("no {id} in {conversations:#?}"))
}

/// The ids reported, in order.
pub fn ids(conversations: &[Value]) -> Vec<String> {
    conversations
        .iter()
        .map(|c| c["id"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// A conversation's one thread's messages.
pub fn messages_of(conversation: &Value) -> &Vec<Value> {
    conversation["threads"][0]["messages"].as_array().unwrap()
}

/// A conversation's words, in order, each without the line break that ends
/// a plain-text part's last line, which the adapter keeps (§FS-interfaces.3.4).
pub fn words(conversation: &Value) -> Vec<String> {
    messages_of(conversation)
        .iter()
        .map(|m| {
            let text = m["text"].as_str().unwrap_or_default();
            text.strip_suffix("\r\n").unwrap_or(text).to_owned()
        })
        .collect()
}

/// A conversation's reply descriptor, handed back verbatim as a target.
pub fn descriptor(conversation: &Value) -> Value {
    conversation["threads"][0]["reply"].clone()
}

/// A mail to the owner from `from`, with `id`, `subject` and `text`.
pub fn to_owner(id: &str, from: &str, subject: &str, text: &str) -> Mail {
    Mail::new()
        .id(id)
        .from(from)
        .to(OWNER)
        .subject(subject)
        .date("Tue, 01 Dec 2026 09:00:00 +0000")
        .text(text)
}

/// The time `secs` seconds from now, in RFC 3339, for a mail that arrives
/// after something Akoe did at the real clock.
pub fn from_now(secs: u64) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let now = Timestamp::from_unix_nanos(nanos as i128).unwrap();
    now.plus(Duration::from_secs(secs)).to_string()
}
