//! The command line for programs and people, played against the built `akoed`
//! on a synthetic mail account on the fake network, driven only through
//! `akoe` and `akoe-forge` as programs, a person and ephor drive it
//! (§FS-interfaces.4, §FS-interfaces.7, §FS-record.2.3).
//!
//! The account is crop-warden's `mail-sourcing`, as the examples of
//! §FS-interfaces.4 name it. Every address is under example.org or
//! example.com and every person is Ana, Bo or Cy (§FS-privacy.3). Every
//! answer `akoe-forge` prints is held to ephor's vendored schema.

mod backup;
mod failures;
mod install;
mod operation;
mod person;
mod send;
mod thread;
mod wait;

use std::io::Write;
use std::process::Output;
use std::time::{Duration, Instant};

use akoe_testkit::ephor;
use akoe_testkit::ephor_schema::EphorSchemas;
use akoe_testkit::{Akoed, FakeAccount};
use serde_json::{Value, json};

/// The account the examples name.
pub const ACCOUNT: &str = "mail-sourcing";

/// The supplier crop-warden writes to.
pub const SUPPLIER: &str = "orders@supplier.example.org";

/// The owner's address on the account.
pub const OWNER: &str = "owner@example.org";

/// `akoe.toml`: the one account, the owner's mail identity.
pub const MAIN: &str = r#"accounts = ["mail-sourcing"]

[identities]
mail = ["owner@example.org"]
"#;

/// `mail-sourcing.toml`: an ordinary IMAP account crop-warden may send on,
/// reading all delivered mail, Sent and an archive folder.
pub const MAIL_SOURCING: &str = r#"network = "mail"
senders = ["crop-warden"]

[mail]
address = "owner@example.org"
imap = { host = "imap.example.org" }
smtp = { host = "smtp.example.org" }

[[scope]]
provider = "mail-sourcing"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#;

/// What a client run printed and how it exited.
#[derive(Debug, Clone)]
pub struct Ran {
    /// The exit code.
    pub code: i32,
    /// stdout.
    pub out: String,
    /// stderr.
    pub err: String,
}

impl Ran {
    pub fn of(o: Output) -> Self {
        Self {
            code: o.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&o.stdout).into_owned(),
            err: String::from_utf8_lossy(&o.stderr).into_owned(),
        }
    }

    /// stdout as JSON; panics, showing both streams, where it is not.
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.out).unwrap_or_else(|e| panic!("{e}: {self:?}"))
    }

    /// The one line on stderr, without its newline.
    pub fn line(&self) -> &str {
        assert_eq!(self.err.lines().count(), 1, "one line on stderr: {self:?}");
        self.err.trim_end()
    }
}

/// A running `akoed` with `mail-sourcing` on the fake network.
pub struct Session {
    /// The daemon.
    pub d: Akoed,
    /// The account's fake directory.
    pub fake: FakeAccount,
    schemas: EphorSchemas,
}

impl Session {
    /// A daemon configured with `mail-sourcing`, not yet started.
    pub fn new() -> Self {
        Self::with(MAIN, &[(ACCOUNT, MAIL_SOURCING)])
    }

    /// A daemon with the configuration `main` and `accounts`, the first
    /// account on the fake network, not yet started.
    pub fn with(main: &str, accounts: &[(&str, &str)]) -> Self {
        let d = Akoed::new().expect("the test binaries are built");
        d.write_config(main, accounts).unwrap();
        let fake = d.fake(accounts[0].0).unwrap();
        Self {
            d,
            fake,
            schemas: EphorSchemas::load(),
        }
    }

    /// The same daemon, started.
    pub fn started(mut self) -> Self {
        self.d.start().unwrap();
        self
    }

    /// Runs `akoe` with `args`.
    pub fn akoe(&self, args: &[&str]) -> Ran {
        Ran::of(self.d.akoe(args, None).unwrap())
    }

    /// Runs `akoe` with `args`, writing `stdin`.
    pub fn akoe_typing(&self, args: &[&str], stdin: &str) -> Ran {
        Ran::of(self.d.akoe(args, Some(stdin)).unwrap())
    }

    /// Runs `akoe-forge <subcommand>` with ephor's `request` on stdin.
    pub fn forge(&self, subcommand: &str, request: &Value) -> Ran {
        Ran::of(self.d.forge(&[subcommand], &request.to_string()).unwrap())
    }

    /// The block `akoe config sources` proposes for the account.
    pub fn block(&self) -> Value {
        ephor::source_block(ACCOUNT, "/usr/bin/akoe-forge", ACCOUNT, "all", 60)
    }

    /// `akoe-forge messages` as ephor's refresh runs it: exit 0, the answer
    /// held to ephor's schema.
    pub fn messages(&self) -> Value {
        let ran = self.forge("messages", &ephor::messages(&self.block(), ""));
        assert_eq!(ran.code, 0, "{ran:?}");
        let answer = ran.json();
        self.schemas
            .check_forge("messages_response", &answer)
            .unwrap();
        answer
    }

    /// `akoe-forge reply` on `target` as ephor's `p` sends it: the exit and
    /// the answer, held to ephor's schema.
    pub fn reply(&self, target: &Value, text: &str) -> (i32, Value) {
        let request = ephor::reply(&self.block(), "", target, text);
        let ran = self.forge("reply", &request);
        let answer = ran.json();
        self.schemas.check_forge("reply_response", &answer).unwrap();
        (ran.code, answer)
    }

    /// Writes `body` to a file of its own and answers its path.
    pub fn body(&self, name: &str, body: &[u8]) -> String {
        let file = self.d.home().join(format!("body-{name}.txt"));
        std::fs::write(&file, body).unwrap();
        file.to_str().unwrap().to_owned()
    }

    /// `akoe send` as crop-warden under `key`: `dest` are the destination's
    /// options, the body written to a file of its own.
    pub fn send(&self, key: &str, dest: &[&str], body: &str) -> Ran {
        let file = self.body(key, body.as_bytes());
        let mut args = vec![
            "send",
            "--account",
            ACCOUNT,
            "--as",
            "crop-warden",
            "--key",
            key,
        ];
        args.extend_from_slice(dest);
        args.extend_from_slice(&["--body-file", &file]);
        self.akoe(&args)
    }

    /// A new mail to the supplier about seed potatoes, under `key`.
    pub fn send_lead(&self, key: &str, body: &str) -> Ran {
        self.send(key, &["--to", SUPPLIER, "--subject", "Seed potatoes"], body)
    }

    /// Appends one command to the fake account.
    pub fn command(&self, c: Value) {
        command(&self.fake, c);
    }

    /// The `Message-ID`s the fake's submissions carried, in order.
    pub fn submitted_ids(&self) -> Vec<String> {
        records(&self.fake, "submission")
            .into_iter()
            .filter_map(|r| r["native_id"].as_str().map(str::to_owned))
            .collect()
    }

    /// How many submissions reached the fake network.
    pub fn submissions(&self) -> usize {
        self.fake.submissions().unwrap()
    }
}

/// Appends one command to `fake`, as a JSON line.
pub fn command(fake: &FakeAccount, c: Value) {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fake.dir().join("commands.jsonl"))
        .unwrap();
    writeln!(f, "{c}").unwrap();
}

/// The fake's records of kind `kind`, such as `submission`.
pub fn records(fake: &FakeAccount, kind: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(fake.dir().join("records.jsonl")).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["record"] == kind)
        .collect()
}

/// A mail from `from` to `to`, sent at `at`, as the fake reports it.
pub fn mail(id: &str, from: &str, to: &str, at: &str, words: &str) -> Value {
    json!({
        "native_id": id,
        "author": from,
        "sent_at": at,
        "received_at": at,
        "words": words,
        "attachments": {"kind": "known", "files": []},
        "addressing": {"mentions": []},
        "recipients": {"to": [to], "cc": [], "bcc": []},
    })
}

/// A mail thread every later read finds, named by `aliases`.
pub fn mailbox(aliases: &[&str], messages: Vec<Value>) -> Value {
    json!({
        "do": "mailbox",
        "conversation": {
            "venue": {"kind": "mail-thread", "aliases": aliases},
            "messages": messages,
        },
    })
}

/// Waits up to ten seconds for `done`.
pub fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
