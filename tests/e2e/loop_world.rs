//! The loop's world: `akoed` with `mail-me` on the test mail servers and
//! `wa-me` on the fake network, and the pinned ephor configured from what
//! `akoe config sources` printed, pasted unchanged as a person pastes it
//! (§FS-loop.1.3, §FS-interfaces.2.3).
//!
//! ephor runs with a home, a registry and a `status.json` of its own, and
//! this world's `bin/` first on its `PATH`. `bin/akoe-forge` is the command
//! the printed blocks name: it keeps each request and answer, then becomes
//! the built `akoe-forge`, so ephor's timeout still ends the real process,
//! and every answer ephor read is held to ephor's vendored forge schema
//! (§FS-interfaces.3). Told to lose the next reply's acknowledgement, it lets
//! the built `akoe-forge` finish, keeps its answer, and gives ephor nothing
//! but a failed call, as a connection lost after Akoe answered would. `bin/akoe` runs the built `akoe` and keeps each envelope
//! `akoe attention` wrote, held to the answer schema (§FS-interfaces.8).
//! `bin/rhei` is a runner that runs nothing and reports no live run, so
//! ephor's work commands are bound. The registry has `me`, with no checkout,
//! claiming the proposed fallback sources (§FS-privacy.5.4), and `supplier`,
//! claiming the supplier's address. Every name, address and number is
//! synthetic (§FS-privacy.3).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, Instant};

use akoe_testkit::{Akoed, FakeAccount, ImapConfig, Mail, Served, SmtpConfig};
use serde_json::{Value, json};

/// The owner's mailbox.
pub const OWNER: &str = "owner@example.org";
/// The supplier whose project the registry has.
pub const SUPPLIER: &str = "orders@supplier.example.org";
/// Ana's WhatsApp chat.
pub const ANA: &str = "15550142@s.whatsapp.net";

/// How a world is made.
#[derive(Debug, Clone)]
pub struct Options {
    /// The IMAP server's setup.
    pub imap: ImapConfig,
    /// The chat account's own `timeout_seconds`, where not its network's.
    pub chat_timeout: Option<u32>,
    /// The mail account's own `timeout_seconds`, where not its network's.
    pub mail_timeout: Option<u32>,
    /// The keeper's maximum lease age.
    pub lease_seconds: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            imap: ImapConfig::default(),
            chat_timeout: None,
            mail_timeout: None,
            lease_seconds: 600,
        }
    }
}

/// `akoed`, its peers and the pinned ephor, configured as §FS-loop.1.3 says.
pub struct World {
    /// The daemon.
    pub d: Akoed,
    /// The mail servers of `mail-me`.
    pub peers: Served,
    /// `wa-me` on the fake network.
    pub wa: FakeAccount,
    /// What `akoe config sources` printed.
    pub proposal: Value,
    dir: tempfile::TempDir,
    pub(crate) ephor: PathBuf,
    words: Vec<String>,
    checked: bool,
}

impl World {
    /// A world with the default options; `ephor` is the pinned build.
    pub fn new(ephor: PathBuf) -> Self {
        Self::with(ephor, Options::default())
    }

    /// A world made as `options` says.
    pub fn with(ephor: PathBuf, options: Options) -> Self {
        let peers = Served::start(options.imap.clone(), SmtpConfig::default());
        for (folder, validity) in [("INBOX", 7), ("Archive", 8), ("Sent", 9)] {
            peers.imap.create(folder, validity);
        }
        let mut d = Akoed::new().expect("the test binaries are built");
        let dir = tempfile::Builder::new()
            .prefix("akoe-loop")
            .tempdir()
            .unwrap();
        for sub in ["bin", "forge-log", "me", "supplier", "private"] {
            fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        let ca = d.home().join("ca.pem");
        fs::write(&ca, peers.ca.root_pem()).unwrap();
        let forge = dir.path().join("bin").join("akoe-forge");
        let (main, mail, chat) = akoe_config(&peers, &ca, &forge, &options);
        d.write_config(&main, &[("mail-me", &mail), ("wa-me", &chat)])
            .unwrap();
        let secrets = d.secrets_dir("mail-me");
        fs::create_dir_all(&secrets).unwrap();
        fs::write(secrets.join("secret"), "app-password\n").unwrap();
        let wa = d.fake("wa-me").unwrap();
        install(dir.path(), &d);
        d.start().unwrap();
        let mut world = Self {
            d,
            peers,
            wa,
            proposal: Value::Null,
            dir,
            ephor,
            words: Vec::new(),
            checked: false,
        };
        world.lease();
        // The keeper catches up on its own time; a refresh before it would
        // find `wa-me` unable to vouch (§FS-record.3.2).
        world.eventually("wa-me's lease", || world.vouches("wa-me"));
        world.proposal = world.akoe_json(&["config", "sources"]);
        world.paste();
        world
    }

    /// ephor's directory: its home, registry, `status.json` and state.
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// Writes ephor's registry and `status.json` from the proposal, unchanged
    /// (§FS-loop.1.3): the site sources, `me`'s attention provider, the
    /// private list with a root, and `me`'s fallback claim.
    fn paste(&self) {
        let p = &self.proposal;
        let row = |id: &str| {
            json!({"id": id, "type": "monorepo", "display_name": id,
                   "root": self.dir().join(id), "main_branch": "main", "branches": []})
        };
        let mut me = row("me");
        me["fallback_sources"] = p["fallback_sources"]["me"].clone();
        let mut supplier = row("supplier");
        supplier["addresses"] = json!([SUPPLIER]);
        let registry = json!({
            "project_types": [{
                "id": "monorepo", "layout": "monorepo",
                "repos": [{"id": "repo", "path": ".", "role": "Repository root",
                           "required": true, "update_mode": "branch",
                           "default_branch": "{branch}"}],
                "agents": {"template": self.dir().join("agents.tmpl"),
                           "structure_intro": "One root.", "summary_template": "{display_name}"}
            }],
            "hook_sets": [],
            "projects": [me, supplier]
        });
        fs::write(self.dir().join("agents.tmpl"), "# AGENTS.md\n").unwrap();
        write_json(&self.dir().join("workspaces.json"), &registry);
        let private_root = self.dir().join("private").join("{project}");
        self.configure(json!({
            "defaults": {"ttl_seconds": 600},
            "sources": p["sources"],
            "projects": {
                "me": {"providers": p["providers"]["me"]},
                "supplier": {"providers": []}
            },
            "work": {
                "runner": "rhei",
                "private": {"sources": p["private_sources"], "root": private_root}
            }
        }));
    }

    /// Replaces ephor's `status.json`.
    pub fn configure(&self, status: Value) {
        write_json(&self.status_path(), &status);
    }

    /// ephor's `status.json`, as it stands.
    pub fn status(&self) -> Value {
        read_json(&self.status_path())
    }

    pub(crate) fn status_path(&self) -> PathBuf {
        self.dir().join("status.json")
    }

    /// The keeper's session catches up and holds its lease (§FS-record.3.2).
    pub fn lease(&self) {
        crate::loop_script::lease(&self.wa);
    }

    /// Whether `akoe status` says `account` vouches for what it has seen.
    pub fn vouches(&self, account: &str) -> bool {
        let status = self.akoe_json(&["status"]);
        let accounts = status["accounts"]
            .as_array()
            .expect("status lists accounts");
        accounts
            .iter()
            .find(|a| a["account"] == account)
            .is_some_and(|a| a["vouches"] == true)
    }

    /// `akoe <args>`: exit code and stdout as JSON, or stdout and stderr.
    pub fn akoe(&self, args: &[&str]) -> (i32, Value) {
        let out = self.d.akoe(args, None).unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let value = serde_json::from_str(&text).unwrap_or_else(
            |_| json!({"stdout": text, "stderr": String::from_utf8_lossy(&out.stderr)}),
        );
        (out.status.code().unwrap_or(-1), value)
    }

    /// `akoe <args>`, which must exit 0, as JSON.
    pub fn akoe_json(&self, args: &[&str]) -> Value {
        let (code, value) = self.akoe(args);
        assert_eq!(code, 0, "akoe {args:?}: {value}");
        value
    }

    /// Delivers the supplier's mail `id` to INBOX at `at`, saying `text`,
    /// answering `parent` where given.
    pub fn deliver(&mut self, id: &str, subject: &str, text: &str, parent: Option<&str>, at: &str) {
        let mut mail = Mail::new()
            .id(id)
            .from(SUPPLIER)
            .to(OWNER)
            .subject(subject)
            .date(&rfc2822(at))
            .text(text);
        if let Some(p) = parent {
            mail = mail.in_reply_to(p).references(p);
        }
        self.peers.imap.deliver("INBOX", mail.build(), at);
        self.words.extend([subject.to_owned(), text.to_owned()]);
    }

    /// Files the owner's mail `id`, sent to the supplier from another client
    /// such as the phone, in Sent at `at`, answering `parent` (§FS-record.6.1).
    pub fn file_sent(&mut self, id: &str, subject: &str, text: &str, parent: &str, at: &str) {
        let mail = Mail::new()
            .id(id)
            .from(OWNER)
            .to(SUPPLIER)
            .subject(subject)
            .date(&rfc2822(at))
            .in_reply_to(parent)
            .references(parent)
            .text(text);
        self.peers.imap.deliver("Sent", mail.build(), at);
        self.words.extend([subject.to_owned(), text.to_owned()]);
    }

    /// The next `akoe-forge reply` runs to its end and its answer is kept, but
    /// ephor reads no answer and a failed call (see the module's doc).
    pub fn lose_next_acknowledgement(&self) {
        fs::write(self.dir().join(LOSE), "").unwrap();
    }

    /// Where the world's wrappers keep each call (see [`crate::loop_contract`]).
    pub fn forge_log(&self) -> PathBuf {
        self.dir().join("forge-log")
    }

    /// Remembers `words` as content the daemon's log must never carry.
    pub fn content(&mut self, words: &str) {
        self.words.push(words.to_owned());
    }

    /// Every message the SMTP server took whole.
    pub fn submissions(&self) -> usize {
        self.peers.smtp.submissions().len()
    }

    /// How many submissions the SMTP server's command log shows: each `DATA`
    /// it was sent, held to the messages it took whole.
    pub fn smtp_attempts(&self) -> usize {
        let data = self.peers.smtp.log().count("DATA");
        assert_eq!(
            data,
            self.submissions(),
            "every DATA carried a whole message"
        );
        data
    }

    /// Waits up to ten seconds for `done`.
    pub fn eventually(&self, what: &str, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < until, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Holds every logged `akoe-forge` answer and `akoe attention` envelope to
    /// ephor's vendored schemas, and the daemon's log to carrying no content
    /// (§FS-privacy.2.3); answers how many answers were checked.
    pub fn check(&mut self) -> usize {
        self.checked = true;
        let n = crate::loop_contract::check_log(&self.forge_log());
        let log = self.d.log();
        for w in self
            .words
            .iter()
            .map(String::as_str)
            .chain(["example.org", "example.com"])
        {
            assert!(!log.contains(w), "akoed's log carries {w:?}:\n{log}");
        }
        n
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if !self.checked && !std::thread::panicking() {
            self.check();
        }
    }
}

/// `akoe.toml` and the two accounts' files.
fn akoe_config(
    peers: &Served,
    ca: &Path,
    forge: &Path,
    options: &Options,
) -> (String, String, String) {
    let main = format!(
        r#"forge = "{}"
accounts = ["mail-me", "wa-me"]

[identities]
mail = ["{OWNER}"]
whatsapp = ["+15550100"]
"#,
        forge.display()
    );
    let timeout = |t: Option<u32>| {
        t.map(|t| format!("timeout_seconds = {t}\n"))
            .unwrap_or_default()
    };
    let mail_timeout = timeout(options.mail_timeout);
    let mail = format!(
        r#"network = "mail"
{mail_timeout}
[mail]
address = "{OWNER}"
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
    let timeout = timeout(options.chat_timeout);
    let chat = format!(
        r#"network = "whatsapp"
identity = "+15550100"
max_lease_age_seconds = {}
{timeout}
[[scope]]
provider = "wa-me-direct"
name = "direct"
selection = "direct"
"#,
        options.lease_seconds
    );
    (main, mail, chat)
}

/// The file whose presence loses the next reply's acknowledgement.
const LOSE: &str = "lose-acknowledgement";

/// The three commands on ephor's `PATH` (see the module's doc).
fn install(dir: &Path, d: &Akoed) {
    let log = dir.join("forge-log");
    let forge = format!(
        "#!/usr/bin/env bash\n\
         n=\"$(date +%s%N)-$$\"\n\
         printf '%s' \"${{1:-}}\" > '{log}'/\"$n.cmd\"\n\
         cat > '{log}'/\"$n.in\"\n\
         if [ \"${{1:-}}\" = reply ] && rm '{lose}' 2>/dev/null; then\n\
         \x20 '{real}' \"$@\" < '{log}'/\"$n.in\" > '{log}'/\"$n.out\" 2> '{log}'/\"$n.err\"\n\
         \x20 : > '{log}'/\"$n.lost\"\n\
         \x20 exit 1\n\
         fi\n\
         exec > >(tee '{log}'/\"$n.out\") 2> >(tee '{log}'/\"$n.err\" >&2) \
         < '{log}'/\"$n.in\"\n\
         exec '{real}' \"$@\"\n",
        log = log.display(),
        lose = dir.join(LOSE).display(),
        real = d.binaries().forge.display()
    );
    let akoe = format!(
        "#!/usr/bin/env bash\n\
         '{real}' \"$@\"\n\
         code=$?\n\
         if [ \"${{1:-}}\" = attention ] && [ -s \"${{EPHOR_ANSWER:-}}\" ]; then\n\
         \x20 cp \"$EPHOR_ANSWER\" '{log}'/\"$(date +%s%N)-$$.answer\"\n\
         fi\n\
         exit $code\n",
        log = log.display(),
        real = d.binaries().akoe.display()
    );
    let rhei = format!(
        "#!/usr/bin/env bash\n\
         printf '%s\\n' \"$*\" >> '{}'\n\
         case \"${{1:-}}\" in\n\
         \x20 runs) echo '[]' ;;\n\
         \x20 *) exit 0 ;;\n\
         esac\n",
        dir.join("rhei.calls").display()
    );
    for (name, body) in [("akoe-forge", forge), ("akoe", akoe), ("rhei", rhei)] {
        executable(&dir.join("bin").join(name), &body);
    }
}

fn executable(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// `2026-12-01T09:00:00Z` as a mail's `Date`, `01 Dec 2026 09:00:00 +0000`,
/// which leaves out the optional day of the week.
fn rfc2822(at: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (date, clock) = at
        .trim_end_matches('Z')
        .split_once('T')
        .expect("an RFC 3339 time");
    let mut ymd = date.split('-');
    let (y, m, d) = (
        ymd.next().unwrap(),
        ymd.next().unwrap(),
        ymd.next().unwrap(),
    );
    let month = MONTHS[m.parse::<usize>().unwrap() - 1];
    format!("{d} {month} {y} {clock} +0000")
}

/// The time `secs` whole seconds from now, in RFC 3339, for a mail that
/// arrives after something Akoe did at the real clock.
pub fn from_now(secs: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    akoe_model::Timestamp::from_unix_nanos(i128::from(now + secs) * 1_000_000_000)
        .unwrap()
        .to_string()
}

/// What a command said, both streams.
pub fn said(out: &Output) -> String {
    format!(
        "exit {:?}\n{}{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A JSON file.
pub fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// Writes a JSON file.
pub fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap();
}
