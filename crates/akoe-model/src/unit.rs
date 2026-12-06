//! What a source reports a conversation as: a thread, an episode or an
//! exchange, and when and why it sealed (§AR-store.2.1, §FS-names.1.5).
//!
//! Also the reasons a conversation in a room carries, from ephor's closed list
//! (§FS-names.3.2), and a person's retirement of a unit (§FS-record.4.1).

use serde::{Deserialize, Serialize};

use crate::generation::Generation;
use crate::time::Timestamp;

/// A unit's kind (§AR-store.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnitKind {
    /// A native thread, mail included: its one unit, never cut or sealed.
    Thread,
    /// An episode of a stream (§FS-names.1.5).
    Episode,
    /// An exchange in a room read with `addressed` (§FS-names.1.6).
    Exchange,
}

/// Why a unit of a stream sealed (§AR-store.2.1, §FS-names.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SealReason {
    /// The natural close of an episode or an exchange (§FS-names.1.5).
    Closed,
    /// Forced: the room's attention mode changed.
    Mode,
    /// Forced: the declared scope changed.
    Scope,
}

impl SealReason {
    /// Whether this is the natural close, rather than a forced boundary that
    /// leaves a unit still waiting on the owner reported (§FS-names.6).
    pub fn is_natural(self) -> bool {
        self == SealReason::Closed
    }
}

/// When and why a unit sealed; a sealed unit takes no new member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Seal {
    /// When it sealed.
    pub at: Timestamp,
    /// Why.
    pub reason: SealReason,
}

/// A person's retirement of one unit (§FS-record.4.1, §AR-store.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Retirement {
    /// When the person retired it.
    pub at: Timestamp,
    /// The uid that ran `akoe retire`, from the admin socket's peer.
    pub by_uid: u32,
    /// The conversation's generation at that moment; a later inbound change
    /// brings the unit back (§AR-store.2.1).
    pub generation: Generation,
}

/// A fact about the owner's part in a conversation in a room, in ephor's
/// closed vocabulary; Akoe reports no other word (§FS-names.3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// A native mention, reply or quote of the owner; in a mail label room, the
    /// owner in To or Cc.
    Mentioned,
    /// One of the owner's identities wrote a message in it.
    InThread,
    /// One of the owner's identities wrote its first message.
    Authored,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_on_the_wire_are_ephors() {
        let r: Vec<Reason> =
            serde_json::from_str(r#"["mentioned","in-thread","authored"]"#).unwrap();
        assert_eq!(r, [Reason::Mentioned, Reason::InThread, Reason::Authored]);
        assert!(serde_json::from_str::<Reason>("\"direct\"").is_err());
        assert!(serde_json::from_str::<Reason>("\"review-requested\"").is_err());
        assert_eq!(
            serde_json::to_string(&UnitKind::Exchange).unwrap(),
            "\"exchange\""
        );
    }

    #[test]
    fn only_the_close_is_natural() {
        assert!(SealReason::Closed.is_natural());
        assert!(!SealReason::Mode.is_natural() && !SealReason::Scope.is_natural());
    }
}
