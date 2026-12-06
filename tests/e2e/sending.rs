//! The world the sending suite plays in: the built `akoed` with one synthetic
//! IMAP account on the fake network, which reads all delivered mail plus Sent
//! (§FS-record.7), driven only as ephor and programs drive it. ephor's side is
//! `akoe-forge` fed the exact JSON ephor writes, built from the block `akoe
//! config sources` printed for its `status.json` (§FS-interfaces.1.2), and
//! every answer it prints is held to ephor's vendored schema
//! (§FS-interfaces.3.2); a program's side is `akoe` (§FS-interfaces.4). The
//! fake network counts each submission, so a test says how many attempts
//! reached it (§FS-sending.2).
//!
//! Every fixture is synthetic: the supplier at supplier.example.org, the owner
//! at example.org, and crop-warden's leads at example.com (§FS-privacy.3).

use std::io::Write;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use akoe_testkit::ephor;
use akoe_testkit::ephor_schema::EphorSchemas;
use akoe_testkit::{Akoed, FakeAccount};
use serde_json::{Value, json};

/// The owner's identity, which every account here is.
pub const OWNER: &str = "owner@example.org";

/// The supplier every thread here hears from.
pub const SUPPLIER: &str = "orders@supplier.example.org";

/// The account of most tests, as `FS-sending`'s examples name it.
pub const MAIL_ME: &str = "mail-me";

/// `mail-me`'s file: an ordinary IMAP account that crop-warden may send on,
/// whose scope reads INBOX, Sent and an archive folder; `extra` is added at
/// the top, such as `replies = false`.
pub fn account(extra: &str) -> String {
    named_account(MAIL_ME, &format!("senders = [\"crop-warden\"]\n{extra}"))
}

/// The file of account `name`, with `head` at its top.
pub fn named_account(name: &str, head: &str) -> String {
    format!(
        r#"network = "mail"
{head}
[mail]
address = "{OWNER}"
imap = {{ host = "imap.example.org" }}
smtp = {{ host = "smtp.example.org" }}

[[scope]]
provider = "{name}"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#
    )
}

/// One running `akoed` with one mail account on the fake network.
pub struct World {
    /// The daemon.
    pub d: Akoed,
    /// The account's name.
    pub name: &'static str,
    /// The account's fake directory.
    pub fake: FakeAccount,
    block: Value,
    schemas: EphorSchemas,
}

impl World {
    /// `mail-me` as [`account`] writes it with nothing extra, started.
    pub fn new() -> Self {
        Self::with(&account(""), &[])
    }

    /// `mail-me` with the file `text`, started with `env` added.
    pub fn with(text: &str, env: &[(&str, &str)]) -> Self {
        Self::named(MAIL_ME, text, env)
    }

    /// Account `name` with the file `text`, started with `env` added.
    pub fn named(name: &'static str, text: &str, env: &[(&str, &str)]) -> Self {
        let mut d = Akoed::new().expect("the test binaries are built");
        configure(&d, name, text);
        let fake = d.fake(name).unwrap();
        d.start_with(env).unwrap();
        let block = source_block(&d, name);
        Self {
            d,
            name,
            fake,
            block,
            schemas: EphorSchemas::load(),
        }
    }

    /// Stops `akoed`, writes the account's file as `text`, and starts it again.
    pub fn reconfigure(&mut self, text: &str) {
        self.d.stop().unwrap();
        configure(&self.d, self.name, text);
        self.d.start().unwrap();
    }

    /// Appends `command` for the fake network to apply before its next call.
    pub fn script(&self, command: Value) {
        let path = self.fake.dir().join("commands.jsonl");
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(file, "{command}").unwrap();
    }

    /// Puts mail on the server: a thread named by `aliases`, holding
    /// `messages`; a later call naming one of the same ids adds to it.
    pub fn deliver(&self, aliases: &[&str], messages: Vec<Value>) {
        self.script(json!({
            "do": "mailbox",
            "conversation": {
                "venue": {"kind": "mail-thread", "aliases": aliases},
                "messages": messages,
            },
        }));
    }

    /// How many submissions reached the fake network's sender so far.
    pub fn submissions(&self) -> usize {
        self.fake.submissions().unwrap()
    }

    /// The native id the fake rendered for the `n`th submission, from 1.
    pub fn submitted_id(&self, n: usize) -> String {
        let records = self.records("submission");
        records[n - 1]["native_id"].as_str().unwrap().to_owned()
    }

    /// The fake network's records of kind `kind`, such as `follow-up`.
    pub fn records(&self, kind: &str) -> Vec<Value> {
        let path = self.fake.dir().join("records.jsonl");
        let text = std::fs::read_to_string(path).unwrap_or_default();
        text.lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|r| r["record"] == kind)
            .collect()
    }

    /// The block ephor holds for `mail-me`.
    pub fn block(&self) -> &Value {
        &self.block
    }

    /// ephor's refresh: `akoe-forge messages`, which must answer.
    pub fn refresh(&self) -> Vec<Value> {
        let request = ephor::messages(&self.block, "");
        let out = self.d.forge(&["messages"], &request.to_string()).unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        self.schemas
            .check_forge("messages_response", &answer)
            .unwrap();
        answer.as_array().unwrap().clone()
    }

    /// The reply descriptor a refresh puts on row `id`, as ephor saves it.
    pub fn target(&self, id: &str) -> Value {
        let rows = self.refresh();
        let row = rows.iter().find(|r| r["id"] == id);
        let row = row.unwrap_or_else(|| panic!("no row {id} in {rows:?}"));
        row["threads"][0]["reply"].clone()
    }

    /// The exact JSON ephor writes to `akoe-forge reply`.
    pub fn reply_request(&self, target: &Value, text: &str) -> String {
        ephor::reply(&self.block, "", target, text).to_string()
    }

    /// `akoe-forge reply` as ephor runs it: every outcome exits 0, and its
    /// answer is a `reply_response` (§FS-interfaces.3.2).
    pub fn reply(&self, target: &Value, words: &str) -> Value {
        let out = self.forge_reply(&self.reply_request(target, words));
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        self.typed(&out)
    }

    /// `akoe-forge reply` with `request` on stdin, as it ends.
    pub fn forge_reply(&self, request: &str) -> Output {
        self.d.forge(&["reply"], request).unwrap()
    }

    /// A reply's stdout, checked against ephor's `reply_response`.
    pub fn typed(&self, out: &Output) -> Value {
        let answer: Value = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("not one JSON answer: {}", text(out)));
        self.schemas.check_forge("reply_response", &answer).unwrap();
        answer
    }

    /// `akoe-forge reply` started and left running, as ephor starts it
    /// before its timeout.
    pub fn spawn_reply(&self, target: &Value, words: &str) -> Child {
        let bin = self.d.binaries();
        let mut child = Command::new(&bin.forge)
            .arg("reply")
            .env(akoe_rpc::AKOE_SOCKET_DIR, self.d.socket_dir().dir())
            .env(akoe_testkit::akoed::HOME_ENV, self.d.home())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let request = self.reply_request(target, words);
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(request.as_bytes()).unwrap();
        child
    }

    /// `akoe` with `args`: its exit code, its stdout as JSON (null where it
    /// printed none), and its stderr.
    pub fn akoe(&self, args: &[&str]) -> (i32, Value, String) {
        let out = self.d.akoe(args, None).unwrap();
        let json = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.code().unwrap_or(-1), json, err)
    }

    /// `akoe operation --account <account>` by number or `--key`.
    pub fn operation(&self, which: &[&str]) -> (i32, Value) {
        let mut args = vec!["operation", "--account", self.name];
        args.extend_from_slice(which);
        let (code, json, _) = self.akoe(&args);
        (code, json)
    }

    /// `akoe resolve <account> <n> <finding>`, as the person runs it; its exit.
    pub fn resolve(&self, n: u64, finding: &str) -> i32 {
        let n = n.to_string();
        self.akoe(&["resolve", self.name, &n, finding]).0
    }

    /// `akoe attention` as ephor's `custom-status` source runs it: the
    /// envelope it writes to `$EPHOR_ANSWER`, held to ephor's answer schema
    /// (§FS-interfaces.8).
    pub fn attention(&self) -> Value {
        let file = self.d.home().join("ephor-answer.json");
        let out = Command::new(&self.d.binaries().akoe)
            .arg("attention")
            .env(akoe_rpc::AKOE_SOCKET_DIR, self.d.socket_dir().dir())
            .env(akoe_testkit::akoed::HOME_ENV, self.d.home())
            .env("EPHOR_ANSWER", &file)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        let envelope: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        self.schemas.check_answer(&envelope).unwrap();
        envelope
    }

    /// Writes `body` to a file under the home, for `--body-file`.
    pub fn body_file(&self, name: &str, body: &[u8]) -> String {
        let path = self.d.home().join(name);
        std::fs::write(&path, body).unwrap();
        path.to_str().unwrap().to_owned()
    }
}

/// Writes `akoe.toml` naming account `name` alone, and its file `text`.
fn configure(d: &Akoed, name: &str, text: &str) {
    let main = format!("accounts = [\"{name}\"]\n\n[identities]\nmail = [\"{OWNER}\"]\n");
    d.write_config(&main, &[(name, text)]).unwrap();
}

/// The block `akoe config sources` proposes for account `name`, which the
/// person pastes into ephor's `status.json`.
fn source_block(d: &Akoed, name: &str) -> Value {
    let out = d.akoe(&["config", "sources"], None).unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let printed: Value = serde_json::from_slice(&out.stdout).unwrap();
    let sources = printed["sources"].as_array().unwrap();
    let block = sources.iter().find(|b| b["provider"] == name).unwrap();
    block.clone()
}

/// A mail of the supplier's, `id`, to the owner and cc sales, received at
/// `at`, saying `words`.
pub fn supplier(id: &str, at: &str, words: &str) -> Value {
    json!({
        "native_id": id,
        "author": SUPPLIER,
        "sent_at": at,
        "received_at": at,
        "words": words,
        "attachments": {"kind": "known", "files": []},
        "addressing": {"mentions": []},
        "recipients": {"to": [OWNER], "cc": ["sales@supplier.example.org"], "bcc": []},
    })
}

/// The owner's own mail `id` to the supplier, as Sent holds it.
pub fn owners(id: &str, at: &str, words: &str) -> Value {
    let mut m = supplier(id, at, words);
    m["author"] = json!(OWNER);
    m["recipients"] = json!({"to": [SUPPLIER], "cc": [], "bcc": []});
    m
}

/// The supplier thread every five-case row starts from: three messages, so
/// its generation is 3 (§FS-sending.6).
pub const THREAD: [&str; 3] = [
    "<o1@supplier.example.org>",
    "<o2@example.org>",
    "<o3@supplier.example.org>",
];

/// Delivers [`THREAD`]: the supplier asks, the owner answered from another
/// client, the supplier asks again.
pub fn supplier_thread(w: &World) {
    w.deliver(
        &THREAD,
        vec![
            supplier(THREAD[0], "2026-10-07T09:14:00Z", "Order 12: ten crates."),
            owners(THREAD[1], "2026-10-07T10:02:00Z", "Can you do Thursday?"),
            supplier(
                THREAD[2],
                "2026-10-07T11:30:00Z",
                "Thursday works. Confirm?",
            ),
        ],
    );
}

/// Stdout and stderr, for a failed assertion.
pub fn text(out: &Output) -> String {
    format!(
        "exit {:?}\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// Waits up to ten seconds for `done`.
pub fn eventually(what: &str, done: impl FnMut() -> bool) {
    assert!(within(done), "timed out waiting for {what}");
}

/// Whether `done` holds within ten seconds: a wait made while the fake holds
/// a call, so the test releases it before it asserts, rather than leave a
/// thread waiting on it.
pub fn within(mut done: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// Asserts `akoed`'s log carries none of `words`, nor any address
/// (§FS-privacy.2.3).
pub fn log_is_clean(w: &World, words: &[&str]) {
    let log = w.d.log();
    for word in words.iter().chain(&["example.org", "example.com"]) {
        assert!(!log.contains(word), "the log carries {word:?}:\n{log}");
    }
}
