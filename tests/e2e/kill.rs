//! `akoed` killed where a power cut could catch it, started again, and asked
//! what it recovered: a send killed after its admission, its mark, its
//! submission or before its outcome commits ([`send`], [`reply`]); a keeper's
//! message killed between its receipt and its commit ([`keeper`]); and a read
//! killed half way ([`observe`]). An operation found in flight is `unknown`
//! and is never attempted again (§FS-sending.2, §FS-sending.9), a replay is
//! answered from the ledger (§FS-sending.5.1), and no received message is
//! lost (§FS-record.3.5).
//!
//! The daemon is driven only through `akoe-forge`, with the requests ephor
//! writes, and through `akoe`, as ephor and programs drive it; a kill point is
//! set by `AKOE_KILL_AT` on the run that dies. Every fixture is synthetic:
//! example.org and example.com addresses, +1555 numbers, Ana, Bo and Cy
//! (§FS-privacy.3).

mod keeper;
mod observe;
mod reply;
mod send;

use std::io::Write;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use akoe_rpc::AKOE_SOCKET_DIR;
use akoe_testkit::akoed::HOME_ENV;
use akoe_testkit::ephor::{self, source_block};
use akoe_testkit::ephor_schema::EphorSchemas;
use akoe_testkit::{Akoed, FakeAccount, ImapConfig, Served, SmtpConfig};
use serde_json::{Value, json};

/// The variable naming the point `akoed` dies at.
pub const KILL_AT: &str = "AKOE_KILL_AT";

/// The owner's configuration for one account, `name`, on `network`.
pub fn main_config(name: &str, network: &str, identity: &str) -> String {
    format!("accounts = [\"{name}\"]\n\n[identities]\n{network} = [\"{identity}\"]\n")
}

/// A program's or ephor's run: exit code, stdout as JSON (or as a string
/// where it is not JSON), and stderr.
#[derive(Debug, Clone)]
pub struct Run {
    /// The exit code.
    pub code: i32,
    /// Stdout, parsed.
    pub out: Value,
    /// Stderr.
    pub err: String,
}

impl Run {
    /// The run that ended in `out`.
    pub fn of(out: Output) -> Self {
        let text = String::from_utf8_lossy(&out.stdout);
        Self {
            code: out.status.code().unwrap_or(-1),
            out: serde_json::from_str(&text).unwrap_or_else(|_| json!(text.trim())),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }
}

/// The source block `akoe config sources` proposes for `account`'s `all`
/// scope, as ephor holds it.
pub fn block(account: &str) -> Value {
    source_block(account, "akoe-forge", account, "all", 30)
}

/// `akoe-forge messages` with ephor's request; a printed answer is held to
/// ephor's schema.
pub fn forge_messages(d: &Akoed, account: &str) -> Run {
    let request = ephor::messages(&block(account), "");
    let run = Run::of(d.forge(&["messages"], &request.to_string()).unwrap());
    if run.code == 0 {
        EphorSchemas::load()
            .check_forge("messages_response", &run.out)
            .unwrap();
    }
    run
}

/// `akoe-forge reply` on `target` with `text`, with ephor's request; a printed
/// answer is held to ephor's schema.
pub fn forge_reply(d: &Akoed, account: &str, target: &Value, text: &str) -> Run {
    let request = ephor::reply(&block(account), "", target, text);
    let run = Run::of(d.forge(&["reply"], &request.to_string()).unwrap());
    if run.code == 0 {
        EphorSchemas::load()
            .check_forge("reply_response", &run.out)
            .unwrap();
    }
    run
}

/// `akoe` with `args`.
pub fn akoe(d: &Akoed, args: &[&str]) -> Run {
    Run::of(d.akoe(args, None).unwrap())
}

/// `akoe attention`, as ephor's `custom-status` source runs it: the envelope
/// it wrote to `$EPHOR_ANSWER`, held to ephor's answer schema.
pub fn attention(d: &Akoed) -> Value {
    let file = d.home().join("attention.json");
    let out = Command::new(&d.binaries().akoe)
        .arg("attention")
        .env(AKOE_SOCKET_DIR, d.socket_dir().dir())
        .env(HOME_ENV, d.home())
        .env("EPHOR_ANSWER", &file)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let envelope: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    EphorSchemas::load().check_answer(&envelope).unwrap();
    envelope
}

/// `akoe operation --account <account>` by `which`, a number or `--key k`.
pub fn operation(d: &Akoed, account: &str, which: &[&str]) -> Run {
    let mut args = vec!["operation", "--account", account];
    args.extend_from_slice(which);
    akoe(d, &args)
}

/// Waits up to ten seconds for `done`, which is asked again every 20 ms.
pub fn eventually<T>(what: &str, mut done: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(t) = done() {
            return t;
        }
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Asserts that `akoed` ended by itself, as it does at its kill point.
pub fn died(d: &mut Akoed, point: &str) {
    let exit = d.wait_exit(Duration::from_secs(10)).unwrap();
    assert!(exit.is_some(), "{point}: akoed is still running");
    assert!(!d.is_running(), "{point}");
}

/// Appends `command` for the fake account to apply before its next call.
pub fn command(fake: &FakeAccount, command: Value) {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fake.dir().join("commands.jsonl"))
        .unwrap();
    writeln!(file, "{command}").unwrap();
}

/// Replaces the fake account's script with `commands`: the network a
/// restarted `akoed` meets, which plays only what this scene holds.
pub fn scene(fake: &FakeAccount, commands: &[Value]) {
    let path = fake.dir().join("commands.jsonl");
    std::fs::write(&path, "").unwrap();
    for c in commands {
        command(fake, c.clone());
    }
}

/// The fake's records of kind `kind`, such as `ack` or `submission`.
pub fn records(fake: &FakeAccount, kind: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(fake.dir().join("records.jsonl")).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["record"] == kind)
        .collect()
}

/// The supplier every mail fixture hears from.
pub const SUPPLIER: &str = "orders@supplier.example.org";

/// A synthetic IMAP account, `mail-me`, served by the test kit's IMAP and
/// SMTP peers and read by the real mail adapter.
pub struct MailWorld {
    /// The daemon, not yet started.
    pub d: Akoed,
    /// The peers.
    pub peers: Served,
}

impl MailWorld {
    /// The account over fresh peers holding INBOX, Archive and Sent.
    pub fn new() -> Self {
        let peers = Served::start(ImapConfig::default(), SmtpConfig::default());
        for (folder, validity) in [("INBOX", 7), ("Archive", 8), ("Sent", 9)] {
            peers.imap.create(folder, validity);
        }
        let d = Akoed::new().expect("the test binaries are built");
        let ca = d.home().join("ca.pem");
        std::fs::write(&ca, peers.ca.root_pem()).unwrap();
        let account = format!(
            r#"network = "mail"
senders = ["crop-warden"]

[mail]
address = "owner@example.org"
imap = {{ host = "127.0.0.1", port = {}, tls = "implicit" }}
smtp = {{ host = "127.0.0.1", port = {}, tls = "implicit" }}
ca_file = "{}"

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#,
            peers.imap.port(),
            peers.smtp.port(),
            ca.display()
        );
        let main = main_config("mail-me", "mail", "owner@example.org");
        d.write_config(&main, &[("mail-me", &account)]).unwrap();
        let secrets = d.secrets_dir("mail-me");
        std::fs::create_dir_all(&secrets).unwrap();
        std::fs::write(secrets.join("secret"), "app-password\n").unwrap();
        Self { d, peers }
    }

    /// Delivers the supplier's mail `id` saying `text` to INBOX, sent and
    /// received `minute` minutes after nine on 2026-12-01.
    pub fn supplier_mail(&self, id: &str, minute: u32, text: &str) {
        self.deliver(Self::mail(id, minute, text), minute);
    }

    /// As [`Self::supplier_mail`], answering the mail `parent` in its thread.
    pub fn supplier_mail_in_thread(&self, id: &str, parent: &str, minute: u32, text: &str) {
        let mail = Self::mail(id, minute, text)
            .in_reply_to(parent)
            .references(parent);
        self.deliver(mail, minute);
    }

    fn mail(id: &str, minute: u32, text: &str) -> akoe_testkit::Mail {
        akoe_testkit::Mail::new()
            .id(id)
            .from(SUPPLIER)
            .to("owner@example.org")
            .subject("Seed potatoes")
            .date(&format!("Tue, 01 Dec 2026 09:{minute:02}:00 +0000"))
            .text(text)
    }

    fn deliver(&self, mail: akoe_testkit::Mail, minute: u32) {
        let at = format!("2026-12-01T09:{minute:02}:00Z");
        self.peers.imap.deliver("INBOX", mail.build(), &at);
    }

    /// How many messages reached the SMTP peer: each `DATA` begun.
    pub fn submissions(&self) -> usize {
        self.peers.smtp.log().count("DATA")
    }
}
