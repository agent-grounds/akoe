//! A scripted SMTP submission server over TLS, implicit or by `STARTTLS`, for
//! the mail sender's unit and conformance tests (§AR-testing.3).
//!
//! A test chooses a fault at a point of the exchange (the greeting, `EHLO`,
//! `AUTH`, `MAIL`, `RCPT`, `DATA` or the final `.`), runs one attempt, and
//! reads back the command log and every message whose final `.` arrived, so
//! "one attempt is one submission" and the classification of
//! §AR-networks.2 are checked by counting: a 550 at `RCPT` is `rejected`, a
//! reset after the final `.` is `unknown`. A delay answers as ordinarily, only
//! late, so a slow server's 250 still accepts the message. It holds to RFC
//! 6531 as Postfix does: an address past ASCII in `MAIL FROM` or `RCPT TO`
//! is refused unless `MAIL FROM` declared `SMTPUTF8`, which it offers unless
//! told not to.

mod session;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::net::TcpListener;
use tokio::task::AbortHandle;
use tokio_rustls::TlsAcceptor;

use crate::conn::Security;
use crate::log::{CommandLog, Logged};
use crate::tls::TestCa;

/// A point of the SMTP exchange a fault can fire at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Before the greeting.
    Connect,
    /// `EHLO` or `HELO`.
    Ehlo,
    /// `STARTTLS`.
    StartTls,
    /// `AUTH`.
    Auth,
    /// `MAIL FROM`.
    Mail,
    /// `RCPT TO`.
    Rcpt,
    /// `DATA`, before any byte of the message.
    Data,
    /// The final `.`, after the whole message arrived.
    Message,
}

/// What a fault does instead of the ordinary reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reaction {
    /// Answer with this code and text, such as `550 no such user`.
    Reply(u16, String),
    /// Close the connection without answering.
    Drop,
    /// Never answer, and hold the connection open.
    Hang,
    /// Answer as ordinarily, but only after this long: a server slower than
    /// its client's patience (§FS-loop.5).
    Delay(std::time::Duration),
}

/// A fault at a chosen step, fired once.
#[derive(Debug, Clone)]
pub struct SmtpFault {
    /// Where it fires.
    pub at: Step,
    /// Which arrival at that step fires it, counted from 1.
    pub nth: usize,
    /// What it does.
    pub reaction: Reaction,
    seen: usize,
}

impl SmtpFault {
    /// A fault at the first arrival at `at`.
    pub fn new(at: Step, reaction: Reaction) -> Self {
        Self {
            at,
            nth: 1,
            reaction,
            seen: 0,
        }
    }

    /// The same fault at the `n`th arrival instead.
    pub fn nth(mut self, n: usize) -> Self {
        self.nth = n;
        self
    }
}

/// How the peer is set up.
#[derive(Debug, Clone)]
pub struct SmtpConfig {
    /// TLS from the first byte, by `STARTTLS`, or none.
    pub security: Security,
    /// The one user it knows.
    pub user: String,
    /// That user's app password, or OAuth token for `XOAUTH2`.
    pub secret: String,
    /// Whether it offers `SMTPUTF8` (RFC 6531).
    pub smtputf8: bool,
}

impl Default for SmtpConfig {
    fn default() -> Self {
        Self {
            security: Security::Implicit,
            user: "owner@example.org".to_owned(),
            secret: "app-password".to_owned(),
            smtputf8: true,
        }
    }
}

/// A message whose final `.` reached the peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    /// The connection it came on.
    pub connection: u64,
    /// The envelope sender.
    pub mail_from: String,
    /// The envelope recipients.
    pub rcpt_to: Vec<String>,
    /// The message, dot-unstuffed, lines ending in CRLF.
    pub data: Vec<u8>,
    /// Whether the peer answered it with 250.
    pub accepted: bool,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    faults: Vec<SmtpFault>,
    log: Vec<Logged>,
    pub(crate) submissions: Vec<Submission>,
    connections: u64,
    tasks: Vec<AbortHandle>,
}

pub(crate) struct Shared {
    pub(crate) config: SmtpConfig,
    pub(crate) acceptor: TlsAcceptor,
    state: Mutex<State>,
}

impl Shared {
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn open_connection(&self) -> u64 {
        let mut s = self.state();
        s.connections += 1;
        s.connections
    }

    pub(crate) fn log(&self, connection: u64, line: String) {
        self.state().log.push(Logged { connection, line });
    }

    pub(crate) fn fault_at(&self, step: Step) -> Option<Reaction> {
        let mut s = self.state();
        for f in &mut s.faults {
            if f.at == step {
                f.seen += 1;
                if f.seen == f.nth {
                    return Some(f.reaction.clone());
                }
            }
        }
        None
    }
}

/// A running scripted SMTP server on the loopback address.
pub struct SmtpPeer {
    addr: SocketAddr,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for SmtpPeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpPeer")
            .field("addr", &self.addr)
            .finish_non_exhaustive()
    }
}

impl SmtpPeer {
    /// Starts a peer with a certificate from `ca`, on a free port.
    pub async fn start(ca: &TestCa, config: SmtpConfig) -> Self {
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

    /// Adds a fault.
    pub fn fault(&self, fault: SmtpFault) {
        self.shared.state().faults.push(fault);
    }

    /// Every command received so far; `AUTH` responses are masked.
    pub fn log(&self) -> CommandLog {
        CommandLog(self.shared.state().log.clone())
    }

    /// Every message whose final `.` arrived, answered or not.
    pub fn submissions(&self) -> Vec<Submission> {
        self.shared.state().submissions.clone()
    }

    /// How many connections were accepted.
    pub fn connections(&self) -> u64 {
        self.shared.state().connections
    }
}

impl Drop for SmtpPeer {
    fn drop(&mut self) {
        for t in self.shared.state().tasks.drain(..) {
            t.abort();
        }
    }
}
