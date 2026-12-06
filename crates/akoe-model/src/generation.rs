//! A conversation's generation, the counter a reply descriptor carries
//! (§FS-sending.4, §AR-ledger.5).
//!
//! It starts at 0 and advances once per message first observed, accepted
//! operation, finding of `sent`, revision, tombstone and merge; every unit of a
//! stream shares its stream's. A merge takes the set to one past the greater of
//! the two conversations' generations (§AR-store.2).

use std::fmt;

use serde::{Deserialize, Serialize};

/// A conversation's generation (§FS-sending.4).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Generation(pub u64);

impl Generation {
    /// A conversation's generation before anything is observed in it.
    pub const ZERO: Self = Self(0);

    /// The generation one fact advances this one to.
    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }

    /// The generation a merge of two conversations advances their set to:
    /// one past the greater of the two (§AR-store.2, §FS-names.1.4).
    pub fn merged(a: Self, b: Self) -> Self {
        a.max(b).next()
    }

    /// The counter itself.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for Generation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_message_brings_a_thread_to_generation_one() {
        // §FS-sending.4's example: mail H offers €100 and ephor drafts at generation 1.
        assert_eq!(Generation::ZERO.next(), Generation(1));
    }

    #[test]
    fn a_merge_goes_one_past_the_greater() {
        assert_eq!(
            Generation::merged(Generation(3), Generation(5)),
            Generation(6)
        );
        assert_eq!(
            Generation::merged(Generation(5), Generation(3)),
            Generation(6)
        );
    }
}
