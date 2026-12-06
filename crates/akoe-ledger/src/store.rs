//! The store as the ledger sees it: one transaction at a time over the ledger
//! tables and the facts that move a generation (§AR-ledger, §AR-store.3).
//!
//! `akoed` implements these traits over `akoe-store`'s SQLite file, where a
//! transaction is a SQLite transaction, since the store depends on the model
//! alone (§AR-crates.1); the ledger's tests implement them in memory
//! (§AR-testing.2). The ledger writes no SQL and holds no connection. A
//! transaction dropped without [`LedgerTx::commit`] writes nothing, which is
//! how a refusal leaves no trace (§AR-ledger.2).

use akoe_model::mail::MailHeaders;
use akoe_model::{
    CalendarDate, CallerKey, ConversationId, ConversationKey, Generation, NativeId,
    OperationNumber, PersonId, StreamId, Timestamp, UnitKey,
};
use akoe_net::send::FollowUpKind;

use crate::record::OperationRecord;

/// A store failure; the actor answers it `internal` (§AR-rpc.3).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("store: {0}")]
pub struct StoreError(pub String);

/// A store the ledger opens transactions on (§AR-store.1).
pub trait LedgerStore {
    /// One transaction of the account's store.
    type Tx<'a>: LedgerTx
    where
        Self: 'a;

    /// Begins a transaction; dropping it uncommitted rolls it back.
    fn begin(&mut self) -> Result<Self::Tx<'_>, StoreError>;
}

/// The reads and writes the ledger makes inside one transaction
/// (§AR-store.2, §AR-store.3).
///
/// A conversation's merge set is resolved by [`LedgerTx::conversation`], and
/// [`LedgerTx::operations_on`] takes that set, so an operation recorded under
/// either key of a merge blocks both; [`LedgerTx::operations_at`] reads one
/// descriptor's counter, which another key of the set joins only from the
/// merge's generation on (§AR-store.2). The ledger's own commits, the Mark
/// and the Record of an admitted operation and its follow-ups, are never
/// refused for the record quota (§AR-store.5).
pub trait LedgerTx {
    /// Commits every write of the transaction.
    fn commit(self) -> Result<(), StoreError>
    where
        Self: Sized;

    /// The copy's date while the account is restored and no person has
    /// released it (§AR-store.5).
    fn restored_hold(&mut self) -> Result<Option<CalendarDate>, StoreError>;

    /// The record's size in bytes, which admission compares to the quota
    /// (§AR-store.5).
    fn record_bytes(&mut self) -> Result<u64, StoreError>;

    /// The conversation with this key, with its merge set and the set's
    /// generation, or none (§AR-store.2).
    fn conversation(&mut self, key: ConversationKey)
    -> Result<Option<ConversationRow>, StoreError>;

    /// Sets the generation of `key`'s merge set, on its canonical conversation
    /// (§AR-ledger.5).
    fn set_generation(&mut self, key: ConversationKey, to: Generation) -> Result<(), StoreError>;

    /// The fact with the lowest generation above `after` on the counter a
    /// descriptor of `key` was issued on: an `observed`, `revision`,
    /// `tombstone` or `merge` row, or an operation's acceptance or finding of
    /// `sent` (§AR-ledger.2 step 5). That is every fact of `key` itself, and a
    /// fact of another conversation of its merge set only from the merge's
    /// generation on, since before it the two counted apart (§AR-store.2).
    fn first_fact_after(
        &mut self,
        key: ConversationKey,
        after: Generation,
    ) -> Result<Option<GenerationFact>, StoreError>;

    /// The newest message's headers, from the mail index or from an accepted
    /// operation's frozen bytes no read has shown yet (§AR-networks.4).
    fn newest_headers(
        &mut self,
        set: &[ConversationKey],
    ) -> Result<Option<MailHeaders>, StoreError>;

    /// Creates a new mail's conversation: its row with an issued id, its
    /// `thread` unit, and `message_id` as an alias (§AR-ledger.2 step 8).
    fn create_mail_conversation(
        &mut self,
        message_id: &NativeId,
        at: Timestamp,
    ) -> Result<ConversationKey, StoreError>;

    /// Adds `alias` to the conversation, as a retried mail's `Message-ID`.
    fn add_alias(&mut self, key: ConversationKey, alias: &NativeId) -> Result<(), StoreError>;

    /// The conversation of a contact's or group's stream, if Akoe has it.
    fn find_stream(&mut self, stream: &StreamId) -> Result<Option<ConversationKey>, StoreError>;

    /// Creates the stream's conversation, where Akoe has none (§AR-ledger.2).
    fn create_stream(
        &mut self,
        stream: &StreamId,
        at: Timestamp,
    ) -> Result<ConversationKey, StoreError>;

    /// Notes an operation's label on its mail thread, recorded `accepted` or
    /// found `sent`; the store sets the thread's room from the first such
    /// label only (§AR-store.2, §FS-names.3.3).
    fn note_label(&mut self, key: ConversationKey, label: &str) -> Result<(), StoreError>;

    /// Records Akoe's own accepted chat message as an `observed` row of the
    /// owner's, with no generation of its own, and the unit the cutter gives
    /// it, which it returns (§AR-ledger.3).
    fn record_own_message(&mut self, message: &OwnMessage) -> Result<Option<UnitKey>, StoreError>;

    /// The `observed` row of a message, by its native id, if Akoe has seen it.
    fn observed(&mut self, id: &NativeId) -> Result<Option<ObservedRow>, StoreError>;

    /// The number the next operation takes: per account, increasing.
    fn next_operation_number(&mut self) -> Result<OperationNumber, StoreError>;

    /// One operation.
    fn operation(&mut self, number: OperationNumber)
    -> Result<Option<OperationRecord>, StoreError>;

    /// The newest operation under a caller key (§AR-store.3).
    fn newest_with_key(&mut self, key: &CallerKey) -> Result<Option<OperationRecord>, StoreError>;

    /// Every operation on the set's conversations.
    fn operations_on(
        &mut self,
        set: &[ConversationKey],
    ) -> Result<Vec<OperationRecord>, StoreError>;

    /// The operations at `generation` on the counter a descriptor of `key` was
    /// issued on: those of `key` itself, and another conversation of its merge
    /// set's only where `generation` is the merge's or later, since before it
    /// the two counted apart and the same number was two destinations
    /// (§AR-store.2, reading 2026-12-06).
    fn operations_at(
        &mut self,
        key: ConversationKey,
        generation: Generation,
    ) -> Result<Vec<OperationRecord>, StoreError>;

    /// The operation whose assigned native id or network id is `id`.
    fn operation_with_native_id(
        &mut self,
        id: &NativeId,
    ) -> Result<Option<OperationRecord>, StoreError>;

    /// Every operation still `admitted` or `attempting`.
    fn in_flight(&mut self) -> Result<Vec<OperationRecord>, StoreError>;

    /// Inserts an operation.
    fn insert_operation(&mut self, op: &OperationRecord) -> Result<(), StoreError>;

    /// Rewrites an operation's state, ids, diagnosis, resolution, generation,
    /// unit and timestamps; its payload and frozen bytes never change.
    fn update_operation(&mut self, op: &OperationRecord) -> Result<(), StoreError>;

    /// Owes a follow-up for an accepted operation, `pending`.
    fn insert_follow_up(
        &mut self,
        operation: OperationNumber,
        kind: &FollowUpKind,
    ) -> Result<(), StoreError>;

    /// Every follow-up still pending, oldest first.
    fn pending_follow_ups(&mut self) -> Result<Vec<FollowUpRow>, StoreError>;

    /// Marks a follow-up done.
    fn follow_up_done(&mut self, id: FollowUpId, at: Timestamp) -> Result<(), StoreError>;
}

/// A conversation as the ledger reads it (§AR-store.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationRow {
    /// The key asked for.
    pub key: ConversationKey,
    /// Every key of its merge set, the canonical one first; itself alone
    /// where no merge joined it.
    pub set: Vec<ConversationKey>,
    /// The set's generation.
    pub generation: Generation,
    /// The id it is reported under in the current identity epoch.
    pub reported: ConversationId,
    /// Its stream, where it is one.
    pub stream: Option<StreamId>,
    /// A stream's newest unit, which carries the live descriptor.
    pub newest_unit: Option<UnitKey>,
}

/// A fact that advanced a generation, named by a stale refusal
/// (§AR-ledger.2 step 5, §FS-sending.5.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerationFact {
    /// A message first observed.
    Message {
        /// Its native id, so the actor can read its words on mail.
        native_id: NativeId,
        /// Its author.
        author: PersonId,
        /// Its unit, on a stream.
        unit: Option<UnitKey>,
        /// When it was sent.
        at: Timestamp,
        /// Its words, where the store keeps them (§AR-store.4).
        words: Option<String>,
    },
    /// An edit.
    Revision {
        /// The message's author.
        author: PersonId,
        /// Its unit, on a stream.
        unit: Option<UnitKey>,
        /// When it was edited.
        at: Timestamp,
        /// The new words, where the store keeps them.
        words: Option<String>,
    },
    /// A deletion, never with the deleted words.
    Tombstone {
        /// The message's author.
        author: PersonId,
        /// Its unit, on a stream.
        unit: Option<UnitKey>,
        /// When it was deleted.
        at: Timestamp,
        /// The network's own deletion text, where it gave one.
        deletion_text: Option<String>,
    },
    /// An operation recorded `accepted`.
    Accepted(OperationNumber),
    /// A person's finding of `sent`.
    FoundSent(OperationNumber),
    /// A merge with another issued id.
    Merge {
        /// The other id.
        other: ConversationId,
        /// When it was found.
        found_at: Timestamp,
    },
}

/// What the store holds of an observed message (§AR-store.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedRow {
    /// Its conversation.
    pub conversation: ConversationKey,
    /// The generation it advanced its conversation to; none where it advanced
    /// nothing, as Akoe's own message read back (§AR-store.2).
    pub generation: Option<Generation>,
}

/// Akoe's own accepted chat message, recorded with its outcome
/// (§AR-ledger.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnMessage {
    /// The stream's conversation.
    pub conversation: ConversationKey,
    /// The native id the network returned or Akoe assigned.
    pub native_id: NativeId,
    /// The account's own identity.
    pub author: PersonId,
    /// When the network accepted it.
    pub sent_at: Timestamp,
    /// Its words, for a network whose words the store keeps (§AR-store.4).
    pub words: Option<String>,
    /// The operation it is.
    pub operation: OperationNumber,
}

/// A follow-up's row id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FollowUpId(pub u64);

/// A follow-up an accepted operation owes (§AR-store.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUpRow {
    /// Its id.
    pub id: FollowUpId,
    /// The operation.
    pub operation: OperationNumber,
    /// What is owed.
    pub kind: FollowUpKind,
}
