//! What an adapter says of its network, which the actor and `akoe config show`
//! read instead of asking the network (§AR-networks.2, §FS-record.6.3).
//!
//! What a network cannot report is one of these facts, and `akoe config show`
//! states it in words (§AR-networks.5).

use std::time::Duration;

use akoe_model::Network;
use akoe_model::network::Shape;
use akoe_model::time::TimePrecision;

/// The facts of one adapter's network (§AR-networks.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkFacts {
    /// The network.
    pub network: Network,
    /// Reader or keeper (§AR-networks.1).
    pub shape: Shape,
    /// Whether the account can send; admission refuses otherwise
    /// (§AR-ledger.2 step 7).
    pub can_send: bool,
    /// Whether settle has an act at the network; only mail's is true, and only
    /// where the server offers `MOVE` (§AR-networks.4).
    pub can_settle: bool,
    /// Whether the network tracks messages as tasks.
    pub has_tasks: bool,
    /// How edits are seen (§FS-record.6.3).
    pub edits: EditReporting,
    /// How deletions are seen (§FS-record.6.3).
    pub deletions: EditReporting,
    /// Whether reactions are reported; the answer leaves them out otherwise.
    pub reports_reactions: bool,
    /// Whether files are observed; the answer leaves `attachments` out
    /// otherwise (§FS-interfaces.3.4).
    pub observes_attachments: bool,
    /// Whether the network issues a link per conversation (§FS-interfaces.3.4).
    pub issues_links: bool,
    /// Where the words live (§AR-store.4).
    pub words: WordsKept,
    /// The finest step its times carry (§AR-forge.2).
    pub precision: TimePrecision,
}

/// How a network reports edits or deletions (§FS-record.6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditReporting {
    /// It cannot happen: a sent mail is never edited.
    Never,
    /// It happens and is not reported: a mail deleted from the server is no
    /// longer read.
    NotReported,
    /// Reported as the session or the sync delivers it.
    Live,
    /// Seen within the account's edit window, by re-reading it.
    Window(Duration),
}

/// Where a network's words are kept (§AR-store.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordsKept {
    /// Nowhere: read from the server at each refresh, as mail is.
    Nowhere,
    /// In the record: the network keeps no history, as WhatsApp and Signal.
    Record,
    /// In the cache: the network keeps history, as Slack, Discord and Matrix.
    Cache,
}

impl NetworkFacts {
    /// The facts of the mail adapter on an ordinary IMAP server
    /// (§AR-networks.4); `can_settle` follows the server's `MOVE`.
    pub fn mail(offers_move: bool) -> Self {
        Self {
            network: Network::Mail,
            shape: Shape::Reader,
            can_send: true,
            can_settle: offers_move,
            has_tasks: false,
            edits: EditReporting::Never,
            deletions: EditReporting::NotReported,
            reports_reactions: false,
            observes_attachments: true,
            issues_links: false,
            words: WordsKept::Nowhere,
            precision: TimePrecision::Seconds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_keeps_no_words_and_is_never_edited() {
        let f = NetworkFacts::mail(true);
        assert_eq!(f.words, WordsKept::Nowhere);
        assert_eq!(f.edits, EditReporting::Never);
        assert_eq!(f.deletions, EditReporting::NotReported);
        assert!(f.can_settle && !NetworkFacts::mail(false).can_settle);
    }
}
