//! A scripted IMAP peer served from a thread of its own, for a test that has
//! no async runtime, such as one driving the built `akoed` through the
//! harness, whose pairing connects to it (§AR-testing.4.1, §FS-privacy.1).
//!
//! The peer's tasks run on a current-thread runtime that the thread drives
//! until the [`ImapThread`] is dropped; everything a test asks of the peer
//! goes through [`std::ops::Deref`] to the [`ImapPeer`].

use std::ops::Deref;
use std::thread::JoinHandle;

use tokio::sync::oneshot;

use super::{ImapConfig, ImapPeer};
use crate::tls::TestCa;

/// An [`ImapPeer`] running on its own thread.
#[derive(Debug)]
pub struct ImapThread {
    peer: Option<ImapPeer>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl ImapThread {
    /// Starts a peer with a certificate from `ca`, on a free port, and a
    /// thread that serves it.
    pub fn start(ca: &TestCa, config: ImapConfig) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread runtime builds");
        let peer = runtime.block_on(ImapPeer::start(ca, config));
        let (stop, stopped) = oneshot::channel::<()>();
        let thread = std::thread::spawn(move || {
            runtime.block_on(async {
                let _ = stopped.await;
            });
        });
        Self {
            peer: Some(peer),
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Deref for ImapThread {
    type Target = ImapPeer;

    fn deref(&self) -> &ImapPeer {
        self.peer
            .as_ref()
            .expect("the peer lives as long as its thread")
    }
}

impl Drop for ImapThread {
    fn drop(&mut self) {
        drop(self.peer.take());
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
