//! The ledger's store over the account's SQLite file: `akoe-ledger`'s
//! [`LedgerStore`] implemented on `akoe-store`'s typed calls, one SQLite
//! transaction per ledger transaction (§AR-ledger, §AR-store.1).
//!
//! The store depends on the model alone and the ledger reaches it only through
//! its own trait (§AR-crates.1), so the daemon, which depends on both, joins
//! them here. A ledger transaction dropped without `commit` rolls back, so a
//! refusal writes nothing (§AR-ledger.2); its commits never check the record
//! quota, which admission compares itself, and which the Mark, the Record and
//! a follow-up are exempt from (§AR-store.5). Akoe's own chat message is
//! placed by the cutter in the Record transaction (§AR-ledger.3). An observed
//! message is recorded through [`observe::message`], which takes its
//! generation from the ledger's rule (§AR-ledger.5).

pub mod observe;
mod own;
mod rows;

use akoe_ledger::{
    Clock, ConversationRow, FollowUpId, FollowUpRow, GenerationFact, LedgerStore, LedgerTx,
    ObservedRow, OperationRecord, OwnMessage, StoreError,
};
use akoe_model::mail::MailHeaders;
use akoe_model::{
    CalendarDate, CallerKey, ConversationKey, Generation, NativeId, OperationNumber, PersonId,
    Room, StreamId, Timestamp, UnitKey,
};
use akoe_net::send::FollowUpKind;
use akoe_net_mail::MailFolders;
use akoe_store::{AliasOutcome, ConversationVenue, NewConversation, NewestMail, Store, Tx};

pub use own::Cutting;
// The cutter's view of a stream and the writing of its cut, which a read shares
// (§AR-overview.4.1).
pub(crate) use own::{apply as apply_cut, load as load_stream};

/// The message a reply in `key`'s merge set answers, Akoe's own unshown mail
/// placed by the `Date` a read of its Sent copy will report, as the answer
/// places it, and its headers those of the copy a read reports it from,
/// which `copies` picks: the one call the ledger's headers and the actor's
/// fetch both read, so they never answer different messages (§AR-networks.4,
/// §AR-networks.4.1, §AR-forge.2.1).
pub(crate) fn newest_mail(
    tx: &Tx<'_>,
    key: ConversationKey,
    copies: &Copies,
) -> akoe_store::Result<Option<NewestMail>> {
    tx.newest_mail(
        key,
        &|frozen| akoe_net_mail::read_back(frozen).map(|b| b.when),
        &|rows| akoe_net_mail::speaking_copy(rows, &copies.folders, &copies.owner),
    )
}

/// Which copy of a mail held in more than one folder speaks for it, as a read
/// reports it (§AR-networks.4.1).
#[derive(Debug, Clone, Default)]
pub struct Copies {
    /// The folders the account's mail scopes read.
    pub folders: MailFolders,
    /// The owner's identities on the network.
    pub owner: Vec<PersonId>,
}

/// What the store side needs of the account beyond its file.
#[derive(Debug, Clone, Default)]
pub struct AccountSide {
    /// The mail account's address, which a label room is spelled with
    /// (§FS-names.3.3); none on a chat network.
    pub mail_address: Option<String>,
    /// How the account's streams are cut, for Akoe's own chat message; none
    /// on mail, whose threads are not cut (§AR-ledger.3).
    pub cutting: Option<Cutting>,
    /// Which copy of a mail speaks for it, whose headers a reply answers.
    pub copies: Copies,
}

/// An account's store, as the ledger opens transactions on it.
pub struct LedgerDb<'s> {
    store: &'s mut Store,
    clock: &'s dyn Clock,
    side: AccountSide,
}

impl<'s> LedgerDb<'s> {
    /// The ledger's view of `store`; `clock` dates the rows the ledger's own
    /// calls carry no time for, such as an alias or a follow-up.
    pub fn new(store: &'s mut Store, clock: &'s dyn Clock, side: AccountSide) -> Self {
        Self { store, clock, side }
    }
}

/// One ledger transaction: one SQLite transaction on the account's store.
pub struct LedgerDbTx<'t> {
    tx: Tx<'t>,
    clock: &'t dyn Clock,
    side: &'t AccountSide,
}

impl<'t> LedgerDbTx<'t> {
    /// The store transaction underneath, for the writes of the same
    /// transaction that are not the ledger's, such as an observation's rows.
    pub fn store(&self) -> &Tx<'t> {
        &self.tx
    }
}

impl LedgerStore for LedgerDb<'_> {
    type Tx<'a>
        = LedgerDbTx<'a>
    where
        Self: 'a;

    fn begin(&mut self) -> Result<LedgerDbTx<'_>, StoreError> {
        Ok(LedgerDbTx {
            tx: self.store.begin().map_err(rows::fail)?,
            clock: self.clock,
            side: &self.side,
        })
    }
}

impl LedgerTx for LedgerDbTx<'_> {
    fn commit(self) -> Result<(), StoreError> {
        self.tx.commit().map_err(rows::fail)
    }

    fn restored_hold(&mut self) -> Result<Option<CalendarDate>, StoreError> {
        Ok(self.tx.restore_hold().map_err(rows::fail)?.map(|r| r.copy))
    }

    fn record_bytes(&mut self) -> Result<u64, StoreError> {
        self.tx.record_bytes().map_err(rows::fail)
    }

    fn conversation(
        &mut self,
        key: ConversationKey,
    ) -> Result<Option<ConversationRow>, StoreError> {
        rows::conversation(&self.tx, key).map_err(rows::fail)
    }

    fn set_generation(&mut self, key: ConversationKey, to: Generation) -> Result<(), StoreError> {
        self.tx.set_generation(key, to).map_err(rows::fail)
    }

    fn first_fact_after(
        &mut self,
        key: ConversationKey,
        after: Generation,
    ) -> Result<Option<GenerationFact>, StoreError> {
        let fact = self.tx.stale_fact(key, after).map_err(rows::fail)?;
        fact.map(rows::generation_fact).transpose()
    }

    fn newest_headers(
        &mut self,
        set: &[ConversationKey],
    ) -> Result<Option<MailHeaders>, StoreError> {
        match set.first() {
            Some(key) => {
                match newest_mail(&self.tx, *key, &self.side.copies).map_err(rows::fail)? {
                    Some(NewestMail::Headers(headers)) => Ok(Some(headers)),
                    Some(NewestMail::Unindexed(_)) | None => Ok(None),
                }
            }
            None => Ok(None),
        }
    }

    fn create_mail_conversation(
        &mut self,
        message_id: &NativeId,
        at: Timestamp,
    ) -> Result<ConversationKey, StoreError> {
        let created = self
            .tx
            .create_conversation(&NewConversation {
                venue: ConversationVenue::MailThread,
                room: None,
                parent_unknown: false,
                first_seen: at,
            })
            .map_err(rows::fail)?;
        self.add_alias(created.key, message_id)?;
        Ok(created.key)
    }

    fn add_alias(&mut self, key: ConversationKey, alias: &NativeId) -> Result<(), StoreError> {
        match self.tx.add_alias(alias, key, self.clock.now()) {
            Ok(AliasOutcome::Added | AliasOutcome::Known) => Ok(()),
            // Akoe rendered the Message-ID itself; another thread holding it is corrupt.
            Ok(AliasOutcome::Other(other)) => Err(StoreError(format!(
                "the alias of conversation {key} names conversation {other}"
            ))),
            Err(e) => Err(rows::fail(e)),
        }
    }

    fn find_stream(&mut self, stream: &StreamId) -> Result<Option<ConversationKey>, StoreError> {
        let venue = ConversationVenue::Stream(stream.clone());
        self.tx.find_venue(&venue).map_err(rows::fail)
    }

    fn create_stream(
        &mut self,
        stream: &StreamId,
        at: Timestamp,
    ) -> Result<ConversationKey, StoreError> {
        let created = self
            .tx
            .create_conversation(&NewConversation {
                venue: ConversationVenue::Stream(stream.clone()),
                room: None,
                parent_unknown: false,
                first_seen: at,
            })
            .map_err(rows::fail)?;
        Ok(created.key)
    }

    fn note_label(&mut self, key: ConversationKey, label: &str) -> Result<(), StoreError> {
        let Some(address) = &self.side.mail_address else {
            return Ok(());
        };
        let room = Room::mail_label(address, label);
        if room.to_string().parse::<Room>().is_err() {
            // §AR-ledger.3.1: a label that spells no room places nothing; the Record still commits.
            tracing::warn!("conv={} label names no room", key.get());
            return Ok(());
        }
        self.tx.set_label_room(key, &room).map_err(rows::fail)?;
        Ok(())
    }

    fn record_own_message(&mut self, message: &OwnMessage) -> Result<Option<UnitKey>, StoreError> {
        own::record(
            &self.tx,
            self.side.cutting.as_ref(),
            self.clock.now(),
            message,
        )
        .map_err(rows::fail)
    }

    fn observed(&mut self, id: &NativeId) -> Result<Option<ObservedRow>, StoreError> {
        let row = self.tx.observed_native(id).map_err(rows::fail)?;
        Ok(row.map(|(conversation, generation)| ObservedRow {
            conversation,
            generation,
        }))
    }

    fn next_operation_number(&mut self) -> Result<OperationNumber, StoreError> {
        self.tx.next_operation_number().map_err(rows::fail)
    }

    fn operation(
        &mut self,
        number: OperationNumber,
    ) -> Result<Option<OperationRecord>, StoreError> {
        let op = self.tx.operation(number).map_err(rows::fail)?;
        op.map(|op| rows::to_ledger(&self.tx, op)).transpose()
    }

    fn newest_with_key(&mut self, key: &CallerKey) -> Result<Option<OperationRecord>, StoreError> {
        let op = self.tx.operation_by_key(key).map_err(rows::fail)?;
        op.map(|op| rows::to_ledger(&self.tx, op)).transpose()
    }

    fn operations_on(
        &mut self,
        set: &[ConversationKey],
    ) -> Result<Vec<OperationRecord>, StoreError> {
        rows::operations_on(&self.tx, set)
    }

    fn operations_at(
        &mut self,
        key: ConversationKey,
        generation: Generation,
    ) -> Result<Vec<OperationRecord>, StoreError> {
        // Another key of the set counts from the merge that joined it on
        // (§AR-store.2, reading 2026-12-06).
        let merges = self.tx.merges_of(key).map_err(rows::fail)?;
        let joined = merges.iter().filter(|m| m.generation <= generation);
        let counter: Vec<_> = std::iter::once(key)
            .chain(joined.map(|m| m.other))
            .collect();
        let mut ops = rows::operations_on(&self.tx, &counter)?;
        ops.retain(|op| op.generation == Some(generation));
        Ok(ops)
    }

    fn operation_with_native_id(
        &mut self,
        id: &NativeId,
    ) -> Result<Option<OperationRecord>, StoreError> {
        let op = self.tx.operation_by_native_id(id).map_err(rows::fail)?;
        op.map(|op| rows::to_ledger(&self.tx, op)).transpose()
    }

    fn in_flight(&mut self) -> Result<Vec<OperationRecord>, StoreError> {
        let ops = self.tx.in_flight_operations().map_err(rows::fail)?;
        ops.into_iter()
            .map(|op| rows::to_ledger(&self.tx, op))
            .collect()
    }

    fn insert_operation(&mut self, op: &OperationRecord) -> Result<(), StoreError> {
        let row = rows::to_store(&self.tx, op)?;
        self.tx.insert_operation(&row).map_err(rows::fail)
    }

    fn update_operation(&mut self, op: &OperationRecord) -> Result<(), StoreError> {
        let row = rows::to_store(&self.tx, op)?;
        self.tx.rewrite_operation(&row).map_err(rows::fail)
    }

    fn insert_follow_up(
        &mut self,
        operation: OperationNumber,
        kind: &FollowUpKind,
    ) -> Result<(), StoreError> {
        let (kind, target) = rows::follow_up_kind(kind);
        self.tx
            .add_follow_up(operation, kind, target, self.clock.now())
            .map_err(rows::fail)?;
        Ok(())
    }

    fn pending_follow_ups(&mut self) -> Result<Vec<FollowUpRow>, StoreError> {
        let rows = self.tx.pending_follow_ups().map_err(rows::fail)?;
        Ok(rows.into_iter().map(rows::follow_up_row).collect())
    }

    fn follow_up_done(&mut self, id: FollowUpId, at: Timestamp) -> Result<(), StoreError> {
        self.tx
            .follow_up_done(akoe_store::FollowUpId(id.0), at)
            .map_err(rows::fail)
    }
}
