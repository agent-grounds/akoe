//! A fake WhatsApp keeper inside the built `akoed`, as the stream suites drive
//! it: the network is steered through the fake account's directory, and Akoe
//! is read only as ephor and programs read it, through `akoe-forge` with
//! ephor's exact requests and through `akoe` (§FS-record.3.1,
//! §FS-interfaces.1.2, §FS-interfaces.4).
//!
//! The keeper's session stays open and takes each step the test appends, in
//! order; a step is applied once the actor committed the one before it, so
//! [`Keeper::sync`] waits for a message of its own, in a chat no scope holds,
//! to be acknowledged, and everything appended before it has then been
//! committed. Every forge answer is held to ephor's vendored schemas, and
//! every person and number is [`super::fixture`]'s (§FS-privacy.3).

use std::cell::Cell;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use akoe_testkit::ephor_schema::EphorSchemas;
use akoe_testkit::{Akoed, FakeAccount, ephor};
use serde_json::{Value, json};

use super::fixture::{OWNER, OWNER_TOO, ROOM, chat};

/// A chat no scope holds, where [`Keeper::sync`] writes.
const BARRIER: &str = "15550199@s.whatsapp.net";

/// `akoe.toml`: `wa-me` alone, and the owner's two identities.
pub const MAIN: &str = r#"accounts = ["wa-me"]

[identities]
whatsapp = ["+15550100", "+15550101"]
"#;

/// `wa-me.toml` unsplit, its group read in `mode`, its direct chats and rooms
/// in one scope named `all`; `extra` is added at the top.
pub fn account(mode: &str, extra: &str) -> String {
    format!(
        "network = \"whatsapp\"\nidentity = \"+15550100\"\n{extra}\n\
         [attention]\n\"{ROOM}\" = \"{mode}\"\n\n\
         [[scope]]\nprovider = \"wa-me\"\nselection = \"both\"\n\
         excluded = [\"{BARRIER}\"]\n"
    )
}

/// A failed forge call: its exit code and its one stderr line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// The exit code.
    pub code: i32,
    /// stderr, trimmed.
    pub line: String,
}

/// A running `akoed` with `wa-me` on the fake network.
pub struct Keeper {
    /// The daemon.
    pub d: Akoed,
    /// The fake account's directory.
    pub fake: FakeAccount,
    schemas: EphorSchemas,
    barriers: Cell<u32>,
}

impl Keeper {
    /// `akoed` running `account` as `wa-me`, its session open and waiting for
    /// steps; it has no lease until [`Keeper::lease`].
    pub fn start(account: &str) -> Self {
        Self::start_with(MAIN, &[("wa-me", account)])
    }

    /// `akoed` running `main` and `accounts`, every one on the fake network,
    /// `wa-me` among them as [`Keeper::start`] runs it.
    pub fn start_with(main: &str, accounts: &[(&str, &str)]) -> Self {
        let mut d = Akoed::new().expect("the test binaries are built");
        d.write_config(main, accounts).unwrap();
        for (name, _) in accounts {
            d.fake(name).unwrap();
        }
        let fake = d.fake("wa-me").unwrap();
        append(&fake, &json!({"do": "keep-open", "open": true}));
        d.start().unwrap();
        Self {
            d,
            fake,
            schemas: EphorSchemas::load(),
            barriers: Cell::new(0),
        }
    }

    /// Applies `account` as `wa-me`'s new file with `akoe reload`, as a person
    /// does after editing it: the account's actor restarts, and its keeper
    /// starts a new session with no lease. The new session is handed only
    /// what the test appends from now on, since the old one acknowledged
    /// everything it took.
    pub fn reload(&self, account: &str) {
        self.d.write_config(MAIN, &[("wa-me", account)]).unwrap();
        std::fs::write(self.fake.dir().join("commands.jsonl"), "").unwrap();
        self.send(json!({"do": "keep-open", "open": true}));
        let (code, out, err) = self.akoe(&["reload"]);
        assert_eq!(code, 0, "{err}");
        let changed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(changed["changed"], json!(["wa-me"]), "{out}");
    }

    /// Stops `akoed` as its service manager would, lets `meanwhile` queue
    /// what the network holds for the linked device while it is down, and
    /// starts it again: the keeper starts with no lease and is handed what was
    /// queued, never what its last session acknowledged (§FS-record.3.6).
    pub fn restart(&mut self, meanwhile: impl FnOnce(&Self)) {
        self.d.stop().unwrap();
        std::fs::write(self.fake.dir().join("commands.jsonl"), "").unwrap();
        self.send(json!({"do": "keep-open", "open": true}));
        meanwhile(self);
        self.d.start().unwrap();
    }

    /// Appends one command for the fake network.
    pub fn send(&self, command: Value) {
        append(&self.fake, &command);
    }

    /// Appends one keeper step.
    pub fn step(&self, step: Value) {
        self.send(json!({"do": "step", "step": step}));
    }

    /// The network's answer on the receiving connection, then its catch-up:
    /// the lease of §FS-record.3.3, vouching up to now.
    pub fn lease(&self) {
        self.step(json!({"kind": "answer"}));
        self.step(json!({"kind": "catch-up"}));
    }

    /// The session caught up to `at`, as a live session has when a message
    /// sent then arrives (§FS-names.1.5).
    pub fn caught_up_to(&self, at: &str) {
        self.step(json!({"kind": "catch-up-to", "position": at}));
    }

    /// Someone's message arrives in `venue`.
    pub fn deliver(&self, venue: &Value, message: Value) {
        self.step(json!({"kind": "deliver", "venue": venue, "message": message}));
    }

    /// The owner's message from another client, in `venue` (§FS-record.6.1).
    pub fn own(&self, venue: &Value, message: Value) {
        self.step(json!({"kind": "own-sent", "venue": venue, "message": message}));
    }

    /// `m` arriving live in `venue`, the session caught up to its sent time:
    /// from the owner's other client where one of the owner's identities
    /// wrote it, and from someone else otherwise.
    pub fn live(&self, venue: &Value, m: Value) {
        self.caught_up_to(m["sent_at"].as_str().unwrap());
        if m["author"] == OWNER || m["author"] == OWNER_TOO {
            self.own(venue, m);
        } else {
            self.deliver(venue, m);
        }
    }

    /// Waits until every step appended so far was committed.
    pub fn sync(&self) {
        let n = self.barriers.get() + 1;
        self.barriers.set(n);
        let id = format!("barrier-{n}");
        let venue = json!({"kind": "stream", "id": BARRIER});
        self.deliver(
            &venue,
            chat(&id, "+15550199", "Barrier", "2026-11-01T00:00:00Z", "."),
        );
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if self.acked().contains(&id) {
                return;
            }
            assert!(Instant::now() < until, "the keeper never took step {id}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The messages the fake keeper acknowledged to the network, in order.
    pub fn acked(&self) -> Vec<String> {
        let records =
            std::fs::read_to_string(self.fake.dir().join("records.jsonl")).unwrap_or_default();
        records
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|r| r["record"] == "ack")
            .map(|r| r["message"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// The block `akoe config sources` proposes for `account`'s `scope`.
    pub fn block(&self, account: &str, provider: &str, scope: &str) -> Value {
        let forge = self.d.binaries().forge.display().to_string();
        ephor::source_block(provider, &forge, account, scope, 30)
    }

    /// `akoe-forge messages` for `wa-me`'s source `provider` reading `scope`.
    pub fn messages_of(&self, provider: &str, scope: &str) -> Result<Vec<Value>, Failed> {
        self.forge_messages(&self.block("wa-me", provider, scope))
    }

    /// `akoe-forge messages` for the source `block` declares, as ephor asks
    /// it; each answer is held to ephor's schema.
    pub fn forge_messages(&self, block: &Value) -> Result<Vec<Value>, Failed> {
        let request = ephor::messages(block, "");
        self.schemas.check_forge("request", &request).unwrap();
        let out = self.d.forge(&["messages"], &request.to_string()).unwrap();
        let code = out.status.code().expect("akoe-forge exits");
        if code != 0 {
            let line = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            assert_eq!(line.lines().count(), 1, "one stderr line: {line}");
            assert!(out.stdout.is_empty(), "a failure prints no answer");
            return Err(Failed { code, line });
        }
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        self.schemas
            .check_forge("messages_response", &answer)
            .unwrap();
        Ok(answer.as_array().unwrap().clone())
    }

    /// `akoe-forge messages` for the unsplit `wa-me` source.
    pub fn messages(&self) -> Result<Vec<Value>, Failed> {
        self.messages_of("wa-me", "all")
    }

    /// `akoe-forge reply` on `target` with `text`, as ephor posts a settled
    /// draft: the exit code and the typed answer, held to ephor's schema.
    pub fn reply(&self, target: &Value, text: &str) -> (i32, Value) {
        let request = ephor::reply(&self.block("wa-me", "wa-me", "all"), "", target, text);
        let out = self.d.forge(&["reply"], &request.to_string()).unwrap();
        let answer: Value = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
        self.schemas.check_forge("reply_response", &answer).unwrap();
        (out.status.code().expect("akoe-forge exits"), answer)
    }

    /// Asks until the answer satisfies `done`, and returns it.
    pub fn until(&self, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let answer = self.messages();
            if let Ok(a) = &answer
                && done(a)
            {
                return a.clone();
            }
            assert!(
                Instant::now() < until,
                "never answered as expected: {answer:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Asks until the source fails, and returns the failure.
    pub fn until_fails(&self, done: impl Fn(&Failed) -> bool) -> Failed {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            match self.messages() {
                Err(f) if done(&f) => return f,
                other => {
                    assert!(
                        Instant::now() < until,
                        "never failed as expected: {other:?}"
                    );
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Runs `akoe` with `args`: its exit code, stdout and stderr.
    pub fn akoe(&self, args: &[&str]) -> (i32, String, String) {
        let out = self.d.akoe(args, None).unwrap();
        ran(&out)
    }

    /// `akoe thread --account wa-me <id>`, as JSON.
    pub fn thread(&self, id: &str) -> Value {
        let (code, out, err) = self.akoe(&["thread", "--account", "wa-me", id]);
        assert_eq!(code, 0, "{err}");
        serde_json::from_str(&out).unwrap()
    }

    /// `akoe attention` as ephor's custom-status source runs it: the envelope
    /// written to the file `$EPHOR_ANSWER` names, held to ephor's schema
    /// (§FS-interfaces.8).
    pub fn attention(&self) -> Value {
        let file = self.d.home().join("attention.json");
        let _ = std::fs::remove_file(&file);
        let out = Command::new(&self.d.binaries().akoe)
            .arg("attention")
            .env("AKOE_SOCKET_DIR", self.d.socket_dir().dir())
            .env("AKOE_HOME", self.d.home())
            .env("EPHOR_ANSWER", &file)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let (code, stdout, err) = ran(&out);
        assert_eq!((code, stdout.as_str()), (0, ""), "{err}");
        let envelope: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap())
            .expect("the envelope is JSON");
        self.schemas.check_answer(&envelope).unwrap();
        envelope
    }
}

/// The exit code, stdout and stderr of a run.
pub fn ran(out: &Output) -> (i32, String, String) {
    (
        out.status.code().expect("it exits"),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Appends `command` to the fake account's commands.
fn append(fake: &FakeAccount, command: &Value) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fake.dir().join("commands.jsonl"))
        .unwrap();
    writeln!(file, "{command}").unwrap();
}
