//! A scripted IMAP server over TLS, for the mail adapter's unit and
//! conformance tests (§AR-testing.3).
//!
//! A test makes the folders and messages it needs, chooses the faults
//! (drop the connection at a command, never answer it, answer `NO`, carry it
//! out and then drop or hang, or tell of another session's change before its
//! answer, or expunge a message just before it), lets the adapter run, and then reads the
//! command log of each connection and the folders' state: an observe that
//! logs a `SELECT`, a `STORE` or a fetch without `.PEEK` fails the test
//! (§AR-networks.4). It serves what the reader, the sender's Sent filing and
//! settle send: `CAPABILITY`, `STARTTLS`, `LOGIN`, `AUTHENTICATE PLAIN` and
//! `XOAUTH2`, `LIST`, `SELECT`, `EXAMINE`, `SEARCH`, `FETCH`, `STORE`, `COPY`,
//! `MOVE` (unless scripted off), `EXPUNGE`, `APPEND`, `CLOSE`, `LOGOUT`.
//! [`crate::Served`] serves one from a thread of its own, for a test with no
//! runtime that drives the built `akoed`.

mod commands;
mod fetch;
mod search;
mod selected;
mod session;
mod store;

pub use fetch::fetch_marks_seen;
pub use store::{Folder, StoredMessage};

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::net::TcpListener;
use tokio::task::AbortHandle;
use tokio_rustls::TlsAcceptor;

use crate::conn::Security;
use crate::log::{CommandLog, Logged, starts_with_ignore_case};
use crate::tls::TestCa;

/// What a fault does when the command it watches for arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Close the connection without answering.
    Drop,
    /// Never answer, and hold the connection open.
    Hang,
    /// Answer `NO` with this text.
    No(String),
    /// Answer `BAD` with this text.
    Bad(String),
    /// Carry the command out, then close without answering.
    ApplyThenDrop,
    /// Carry the command out, then never answer.
    ApplyThenHang,
    /// Carry the command out, and write this untagged line, such as another
    /// session's flag change, before its answer, as RFC 3501 lets a server
    /// do during any command.
    Unsolicited(String),
    /// Remove message `uid` from `folder`, as another client's expunge does
    /// while the command is on its way, then carry the command out.
    Expunge {
        /// The folder the message leaves.
        folder: String,
        /// Its UID.
        uid: u32,
    },
}

/// A fault at a chosen command, fired once.
#[derive(Debug, Clone)]
pub struct Fault {
    /// The line it fires on, as a prefix of the command without its tag,
    /// ignoring case, such as `UID FETCH` or `EXAMINE "Sent"`.
    pub on: String,
    /// Which matching command fires it, counted from 1 over every connection.
    pub nth: usize,
    /// What it does.
    pub action: Action,
    seen: usize,
}

impl Fault {
    /// A fault on the first command that starts with `on`.
    pub fn new(on: &str, action: Action) -> Self {
        Self {
            on: on.to_owned(),
            nth: 1,
            action,
            seen: 0,
        }
    }

    /// The same fault on the `n`th matching command instead.
    pub fn nth(mut self, n: usize) -> Self {
        self.nth = n;
        self
    }
}

/// How the peer is set up.
#[derive(Debug, Clone)]
pub struct ImapConfig {
    /// TLS from the first byte, by `STARTTLS`, or none.
    pub security: Security,
    /// The one user it knows.
    pub user: String,
    /// That user's app password, or OAuth token for `XOAUTH2`.
    pub secret: String,
    /// Whether it offers `MOVE`.
    pub offers_move: bool,
    /// Whether it says it is Gmail (`X-GM-EXT-1`) and takes `X-GM-LABELS`.
    pub gmail: bool,
}

impl Default for ImapConfig {
    fn default() -> Self {
        Self {
            security: Security::Implicit,
            user: "owner@example.org".to_owned(),
            secret: "app-password".to_owned(),
            offers_move: true,
            gmail: false,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) folders: Vec<Folder>,
    faults: Vec<Fault>,
    connect_fault: Option<Action>,
    log: Vec<Logged>,
    connections: u64,
    tasks: Vec<AbortHandle>,
}

impl State {
    pub(crate) fn folder_mut(&mut self, name: &str) -> Option<&mut Folder> {
        self.folders.iter_mut().find(|f| same_folder(&f.name, name))
    }

    pub(crate) fn folder(&self, name: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| same_folder(&f.name, name))
    }
}

/// `INBOX` is matched in any case; every other name exactly.
pub(crate) fn same_folder(a: &str, b: &str) -> bool {
    a == b || (a.eq_ignore_ascii_case("INBOX") && b.eq_ignore_ascii_case("INBOX"))
}

pub(crate) struct Shared {
    pub(crate) config: ImapConfig,
    pub(crate) acceptor: TlsAcceptor,
    state: Mutex<State>,
}

impl Shared {
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn open_connection(&self) -> (u64, Option<Action>) {
        let mut s = self.state();
        s.connections += 1;
        (s.connections, s.connect_fault.take())
    }

    pub(crate) fn log(&self, connection: u64, line: String) {
        self.state().log.push(Logged { connection, line });
    }

    /// The fault the command `line` fires, if any.
    pub(crate) fn fault_for(&self, line: &str) -> Option<Action> {
        let mut s = self.state();
        for f in &mut s.faults {
            if starts_with_ignore_case(line, &f.on) {
                f.seen += 1;
                if f.seen == f.nth {
                    return Some(f.action.clone());
                }
            }
        }
        None
    }
}

/// A running scripted IMAP server on the loopback address.
pub struct ImapPeer {
    addr: SocketAddr,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for ImapPeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImapPeer")
            .field("addr", &self.addr)
            .finish_non_exhaustive()
    }
}

impl ImapPeer {
    /// Starts a peer with a certificate from `ca`, on a free port.
    pub async fn start(ca: &TestCa, config: ImapConfig) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the loopback address has a free port");
        let addr = listener
            .local_addr()
            .expect("a bound listener has an address");
        let shared = Arc::new(Shared {
            config,
            acceptor: TlsAcceptor::from(ca.server_config()),
            state: Mutex::new(State::default()),
        });
        let accept_shared = Arc::clone(&shared);
        let accept = tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let s = Arc::clone(&accept_shared);
                let task = tokio::spawn(session::serve(tcp, Arc::clone(&s)));
                s.state().tasks.push(task.abort_handle());
            }
        });
        shared.state().tasks.push(accept.abort_handle());
        Self { addr, shared }
    }

    /// The address it listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Creates an empty folder.
    pub fn create(&self, folder: &str, uidvalidity: u32) {
        self.shared
            .state()
            .folders
            .push(Folder::new(folder, uidvalidity));
    }

    /// Delivers `raw` into `folder`, received at `internal_date` (RFC 3339),
    /// unread; returns its UID. The folder must exist.
    pub fn deliver(&self, folder: &str, raw: impl Into<Vec<u8>>, internal_date: &str) -> u32 {
        self.deliver_with_flags(folder, raw, internal_date, &[])
    }

    /// Delivers `raw` with `flags`, such as `\Seen`; returns its UID.
    pub fn deliver_with_flags(
        &self,
        folder: &str,
        raw: impl Into<Vec<u8>>,
        internal_date: &str,
        flags: &[&str],
    ) -> u32 {
        let date = OffsetDateTime::parse(internal_date, &Rfc3339)
            .expect("a fixture's INTERNALDATE is RFC 3339");
        let flags: BTreeSet<String> = flags.iter().map(|f| (*f).to_owned()).collect();
        let mut s = self.shared.state();
        let f = s
            .folder_mut(folder)
            .expect("deliver into a folder that exists");
        f.add(raw.into(), date, flags)
    }

    /// Gives `folder` a new UIDVALIDITY and numbers its messages again from
    /// 1, as a server that rebuilt the folder does.
    pub fn renumber(&self, folder: &str, uidvalidity: u32) {
        let mut s = self.shared.state();
        let f = s.folder_mut(folder).expect("renumber a folder that exists");
        f.uidvalidity = uidvalidity;
        for (i, m) in f.messages.iter_mut().enumerate() {
            m.uid = u32::try_from(i).unwrap_or(u32::MAX - 1) + 1;
        }
        f.uidnext = f.max_uid() + 1;
    }

    /// Removes a message, as another client's expunge does.
    pub fn expunge(&self, folder: &str, uid: u32) {
        let mut s = self.shared.state();
        if let Some(f) = s.folder_mut(folder) {
            f.messages.retain(|m| m.uid != uid);
        }
    }

    /// Adds a fault.
    pub fn fault(&self, fault: Fault) {
        self.shared.state().faults.push(fault);
    }

    /// Makes the next connection meet `action` before any greeting.
    pub fn fault_on_connect(&self, action: Action) {
        self.shared.state().connect_fault = Some(action);
    }

    /// Every command received so far.
    pub fn log(&self) -> CommandLog {
        CommandLog(self.shared.state().log.clone())
    }

    /// A folder as it stands now.
    pub fn folder(&self, name: &str) -> Option<Folder> {
        self.shared.state().folder(name).cloned()
    }

    /// Every folder as it stands now.
    pub fn folders(&self) -> Vec<Folder> {
        self.shared.state().folders.clone()
    }
}

impl Drop for ImapPeer {
    fn drop(&mut self) {
        for t in self.shared.state().tasks.drain(..) {
            t.abort();
        }
    }
}
