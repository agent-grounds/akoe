//! The mail peers served from a thread of their own, for a test that is not
//! async: one that runs the built `akoed` against them, to send, to settle or
//! to pair (§AR-testing.3, §AR-testing.4.1).
//!
//! The thread owns a runtime that serves both peers until the [`Served`] is
//! dropped. Everything a test does to a peer, delivering a message, arming a
//! fault or reading its log, is synchronous already, so the test needs no
//! runtime of its own.

use std::sync::mpsc;
use std::thread::JoinHandle;

use tokio::sync::oneshot;

use crate::imap::{ImapConfig, ImapPeer};
use crate::smtp::{SmtpConfig, SmtpPeer};
use crate::tls::TestCa;

/// An IMAP and an SMTP peer over one test CA, served until dropped.
pub struct Served {
    /// The CA whose root the client trusts.
    pub ca: TestCa,
    /// The IMAP peer.
    pub imap: ImapPeer,
    /// The SMTP peer.
    pub smtp: SmtpPeer,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Served {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Served")
            .field("imap", &self.imap)
            .field("smtp", &self.smtp)
            .finish_non_exhaustive()
    }
}

impl Served {
    /// Starts both peers with `imap` and `smtp`, each on a free port.
    pub fn start(imap: ImapConfig, smtp: SmtpConfig) -> Self {
        let (started, peers) = mpsc::channel();
        let (stop, stopped) = oneshot::channel::<()>();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a test runtime starts");
            rt.block_on(async move {
                let ca = TestCa::new();
                let imap = ImapPeer::start(&ca, imap).await;
                let smtp = SmtpPeer::start(&ca, smtp).await;
                if started.send((ca, imap, smtp)).is_ok() {
                    let _ = stopped.await;
                }
            });
        });
        let (ca, imap, smtp) = peers.recv().expect("the peers start");
        Self {
            ca,
            imap,
            smtp,
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
