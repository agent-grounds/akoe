//! The requests waiting on an attempt in flight: an identical request joins
//! it, starts none, and is answered with its outcome (§AR-ledger.2 step 1,
//! §FS-sending.5.1).
//!
//! The actor holds one per account, adds a waiter when admission answers
//! [`crate::Admission::Join`], and takes them all when the operation's outcome
//! is recorded, answering each from the record.

use std::collections::BTreeMap;

use akoe_model::OperationNumber;

/// Waiters by the operation they wait on.
#[derive(Debug)]
pub struct Joiners<W> {
    waiting: BTreeMap<OperationNumber, Vec<W>>,
}

impl<W> Default for Joiners<W> {
    fn default() -> Self {
        Self {
            waiting: BTreeMap::new(),
        }
    }
}

impl<W> Joiners<W> {
    /// No one waiting.
    pub fn new() -> Self {
        Self::default()
    }

    /// `waiter` waits for `operation`'s outcome.
    pub fn join(&mut self, operation: OperationNumber, waiter: W) {
        self.waiting.entry(operation).or_default().push(waiter);
    }

    /// Everyone waiting for `operation`, in the order they joined; its outcome
    /// is recorded.
    pub fn take(&mut self, operation: OperationNumber) -> Vec<W> {
        self.waiting.remove(&operation).unwrap_or_default()
    }

    /// Whether anyone waits.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }
}
