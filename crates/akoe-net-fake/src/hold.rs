//! A gate a test holds the fake network at: an attempt that hangs, a read that
//! waits, a keeper session that pauses (§AR-testing.2).
//!
//! The test keeps the [`Release`]; the fake waits on the [`Hold`]. Releasing
//! lets the fake go on, with a value where the hold carries one, such as the
//! answer a hung attempt finally gets. Dropping the release lets it go on too,
//! as the network would once the test stops holding it.

use tokio::sync::oneshot;

/// The fake's end: it waits here until released.
#[derive(Debug)]
pub struct Hold<T>(oneshot::Receiver<T>);

/// The test's end: releases the fake, once.
#[derive(Debug)]
pub struct Release<T>(oneshot::Sender<T>);

/// A new gate.
pub fn hold<T>() -> (Hold<T>, Release<T>) {
    let (tx, rx) = oneshot::channel();
    (Hold(rx), Release(tx))
}

impl<T> Hold<T> {
    /// Waits for the release: its value, or `None` once the release is
    /// dropped unused.
    pub async fn wait(self) -> Option<T> {
        self.0.await.ok()
    }
}

impl<T> Release<T> {
    /// Lets the fake go on with `value`.
    pub fn release(self, value: T) {
        let _ = self.0.send(value);
    }

    /// Whether the fake stopped waiting, because what held it was dropped.
    pub fn abandoned(&self) -> bool {
        self.0.is_closed()
    }
}

impl Release<()> {
    /// Lets the fake go on.
    pub fn go(self) {
        self.release(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_hold_waits_for_its_release_or_its_drop() {
        let (h, r) = hold::<u8>();
        r.release(7);
        assert_eq!(h.wait().await, Some(7));
        let (h, r) = hold::<u8>();
        drop(r);
        assert_eq!(h.wait().await, None);
        let (h, r) = hold::<()>();
        drop(h);
        assert!(r.abandoned());
    }
}
