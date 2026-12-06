//! The owner's ephor commands in a loop world: refresh, the feed, a reply
//! typed or drafted, the work board and the Waiting screen, run as the person
//! runs them, with the world's `bin/` first on `PATH` (§FS-loop.2,
//! §FS-loop.3.1, §FS-loop.3.2).
//!
//! A draft is made as ephor makes one: the shipped `answer` recipe is
//! dispatched on the row, and the words are written to the file its request
//! names, which is what a run would have written (§FS-loop.3.1). No run is
//! started; the bound runner runs nothing.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

use crate::loop_world::{World, read_json, said};

/// The flag spellings ephor reads from its environment; none reaches it.
const EPHOR_SPELLINGS: [&str; 9] = [
    "BRANCH", "CHECKOUT", "FROM", "HAND", "ITEM", "ONTO", "PROJECT", "REPORT", "UPSTREAM",
];

impl World {
    /// `ephor <args>`, as the owner runs it, in this world.
    pub fn ephor(&self, args: &[&str]) -> Output {
        self.ephor_command()
            .args(args)
            .output()
            .expect("ephor runs")
    }

    /// The command [`World::ephor`] runs.
    pub fn ephor_command(&self) -> Command {
        let mut cmd = Command::new(&self.ephor);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                cmd.env_remove(key);
            }
        }
        for name in EPHOR_SPELLINGS {
            cmd.env_remove(name);
        }
        let path = std::env::var("PATH").unwrap_or_default();
        let dir = self.dir();
        cmd.current_dir(dir)
            .env("PATH", format!("{}:{path}", dir.join("bin").display()))
            .env("HOME", dir)
            .env("NO_COLOR", "1")
            .env("EPHOR_HOME", dir.join("ephor-home"))
            .env("EPHOR_REGISTRY", dir.join("workspaces.json"))
            .env("EPHOR_STATUS_CONFIG", self.status_path())
            .env("XDG_STATE_HOME", dir.join("state"))
            .env("XDG_DATA_HOME", dir.join("data"))
            .env("XDG_CONFIG_HOME", dir.join("config"))
            .env("XDG_CACHE_HOME", dir.join("cache"))
            .env("AKOE_HOME", self.d.home())
            .env("AKOE_SOCKET_DIR", self.d.socket_dir().dir());
        cmd
    }

    /// `ephor <args>`, which must succeed.
    pub fn ok(&self, args: &[&str]) -> Output {
        let out = self.ephor(args);
        assert!(
            out.status.success(),
            "ephor {args:?} failed: {}",
            said(&out)
        );
        out
    }

    /// `ephor <args> --json`, which must succeed, as JSON.
    pub fn json(&self, args: &[&str]) -> Value {
        let mut all = args.to_vec();
        all.push("--json");
        let out = self.ok(&all);
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("ephor {args:?} printed no JSON ({e}): {}", said(&out)))
    }

    /// `ephor refresh`: every site source once, and `me`'s attention provider.
    pub fn refresh(&self) -> Output {
        self.ephor(&["refresh"])
    }

    /// `ephor refresh`, which must succeed.
    pub fn refreshed(&self) {
        let out = self.refresh();
        assert!(out.status.success(), "refresh failed: {}", said(&out));
    }

    /// Refreshes until `done` holds, as a keeper's events reach the record
    /// on their own time; at most ten seconds.
    pub fn refresh_until(&self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            self.refresh();
            if done(self) {
                return;
            }
            assert!(
                std::time::Instant::now() < until,
                "no refresh showed {what}"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// `ephor feed --json`: every cached row, newest first.
    pub fn feed(&self) -> Vec<Value> {
        match self.json(&["feed"]) {
            Value::Array(rows) => rows,
            other => panic!("feed --json printed {other}"),
        }
    }

    /// The row `id` in `ephor feed --json`, if listed.
    pub fn row(&self, id: &str) -> Option<Value> {
        self.feed().into_iter().find(|r| r["id"] == id)
    }

    /// The row `id`, which must be listed.
    pub fn listed(&self, id: &str) -> Value {
        let feed = self.feed();
        let ids: Vec<&Value> = feed.iter().map(|r| &r["id"]).collect();
        feed.iter()
            .find(|r| r["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("no row {id} in the feed; it lists {ids:?}"))
    }

    /// `ephor reply <row> [words]`: typed words, or the draft where none.
    pub fn reply(&mut self, row: &str, words: Option<&str>) -> Output {
        let mut args = vec!["reply", row];
        if let Some(w) = words {
            args.push(w);
            self.content(w);
        }
        self.ephor(&args)
    }

    /// Drafts `words` on `row` as a run of the `answer` recipe would, and
    /// answers the file the request named.
    pub fn draft(&mut self, row: &str, words: &str) -> PathBuf {
        self.ok(&[
            "work", "dispatch", "--item", row, "--recipe", "answer", "--again",
        ]);
        let ledger = self.ledger();
        let path = ledger["entries"][row]["dispatches"]
            .as_array()
            .and_then(|d| d.last())
            .and_then(|d| d["reply_path"].as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| panic!("the dispatch on {row} names no reply file: {ledger}"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, words).unwrap();
        self.content(words);
        path
    }

    /// ephor's work ledger.
    pub fn ledger(&self) -> Value {
        read_json(&self.dir().join("state/ephor/work.json"))
    }

    /// `ephor thread <row> --json`: the row's messages and its draft.
    pub fn thread(&self, row: &str) -> Value {
        self.json(&["thread", row])
    }

    /// The work board's entry for `item`, if it has one.
    pub fn on_board(&self, item: &str) -> Option<Value> {
        match self.json(&["work", "list"]) {
            Value::Array(entries) => entries.into_iter().find(|e| e["item"] == item),
            other => panic!("work list --json printed {other}"),
        }
    }

    /// Whether the Waiting screen names `item` anywhere.
    pub fn waiting_names(&self, item: &str) -> bool {
        self.json(&["waiting"]).to_string().contains(item)
    }
}
