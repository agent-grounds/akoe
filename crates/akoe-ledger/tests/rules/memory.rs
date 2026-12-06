//! An in-memory ledger store: the ledger's rules proven without a disk
//! (§AR-testing.2, §AR-store.3).
//!
//! A transaction works on a copy of the committed state and replaces it on
//! commit, so a refusal that drops its transaction leaves nothing behind, and
//! a kill point that stops before a commit loses exactly that transaction. The
//! store refuses to change an operation's payload or frozen bytes, which the
//! ledger never does (§FS-sending.9).

use akoe_ledger::{
    ConversationRow, FollowUpId, FollowUpRow, GenerationFact, LedgerStore, LedgerTx, ObservedRow,
    OperationRecord, OwnMessage, StoreError,
};
use akoe_model::mail::MailHeaders;
use akoe_model::{
    CalendarDate, CallerKey, ConversationKey, Generation, NativeId, OperationNumber, StreamId,
    Timestamp, UnitKey,
};
use akoe_net::send::FollowUpKind;

pub use crate::state::{State, mail_thread, stream_row};

/// The store, and how many transactions it committed.
#[derive(Debug, Default)]
pub struct MemoryStore {
    pub state: State,
    pub commits: usize,
}

/// One transaction: a working copy.
pub struct MemoryTx<'a> {
    store: &'a mut MemoryStore,
    pub work: State,
}

impl LedgerStore for MemoryStore {
    type Tx<'a> = MemoryTx<'a>;
    fn begin(&mut self) -> Result<MemoryTx<'_>, StoreError> {
        let work = self.state.clone();
        Ok(MemoryTx { store: self, work })
    }
}

fn missing(what: impl std::fmt::Display) -> StoreError {
    StoreError(format!("no {what}"))
}

impl LedgerTx for MemoryTx<'_> {
    fn commit(self) -> Result<(), StoreError> {
        self.store.state = self.work;
        self.store.commits += 1;
        Ok(())
    }

    fn restored_hold(&mut self) -> Result<Option<CalendarDate>, StoreError> {
        Ok(self.work.restored)
    }

    fn record_bytes(&mut self) -> Result<u64, StoreError> {
        Ok(self.work.record_bytes)
    }

    fn conversation(
        &mut self,
        key: ConversationKey,
    ) -> Result<Option<ConversationRow>, StoreError> {
        let Some(conv) = self.work.conversations.get(&key) else {
            return Ok(None);
        };
        let set = self.work.set_of(key);
        let generation = self.work.conversations[&set[0]].generation;
        Ok(Some(ConversationRow {
            key,
            set,
            generation,
            reported: conv.reported.clone(),
            stream: conv.stream.clone(),
            newest_unit: conv.newest_unit.clone(),
        }))
    }

    fn set_generation(&mut self, key: ConversationKey, to: Generation) -> Result<(), StoreError> {
        let canonical = self.work.canonical(key);
        let conv = self
            .work
            .conversations
            .get_mut(&canonical)
            .ok_or_else(|| missing(key))?;
        conv.generation = to;
        Ok(())
    }

    fn first_fact_after(
        &mut self,
        key: ConversationKey,
        after: Generation,
    ) -> Result<Option<GenerationFact>, StoreError> {
        Ok(self.work.first_fact_after(key, after))
    }

    fn newest_headers(
        &mut self,
        set: &[ConversationKey],
    ) -> Result<Option<MailHeaders>, StoreError> {
        Ok(set
            .iter()
            .find_map(|k| self.work.conversations.get(k)?.headers.clone()))
    }

    fn create_mail_conversation(
        &mut self,
        message_id: &NativeId,
        _at: Timestamp,
    ) -> Result<ConversationKey, StoreError> {
        let key = self.work.next_key();
        Ok(self.work.insert(mail_thread(key, Some(message_id.clone()))))
    }

    fn add_alias(&mut self, key: ConversationKey, alias: &NativeId) -> Result<(), StoreError> {
        let conv = self
            .work
            .conversations
            .get_mut(&key)
            .ok_or_else(|| missing(key))?;
        conv.aliases.push(alias.clone());
        Ok(())
    }

    fn find_stream(&mut self, stream: &StreamId) -> Result<Option<ConversationKey>, StoreError> {
        Ok(self
            .work
            .conversations
            .iter()
            .find(|(_, c)| c.stream.as_ref() == Some(stream))
            .map(|(k, _)| *k))
    }

    fn create_stream(
        &mut self,
        stream: &StreamId,
        _at: Timestamp,
    ) -> Result<ConversationKey, StoreError> {
        Ok(self.work.insert(stream_row(stream)))
    }

    fn note_label(&mut self, key: ConversationKey, label: &str) -> Result<(), StoreError> {
        let conv = self
            .work
            .conversations
            .get_mut(&key)
            .ok_or_else(|| missing(key))?;
        conv.labels.push(label.to_owned());
        Ok(())
    }

    fn record_own_message(&mut self, message: &OwnMessage) -> Result<Option<UnitKey>, StoreError> {
        self.work.own.push(message.clone());
        let row = ObservedRow {
            conversation: message.conversation,
            generation: None,
        };
        self.work.observed.insert(message.native_id.clone(), row);
        Ok(self.work.own_unit.clone())
    }

    fn observed(&mut self, id: &NativeId) -> Result<Option<ObservedRow>, StoreError> {
        Ok(self.work.observed.get(id).cloned())
    }

    fn next_operation_number(&mut self) -> Result<OperationNumber, StoreError> {
        let next = self
            .work
            .operations
            .keys()
            .last()
            .map_or(1, |n| n.get() + 1);
        Ok(OperationNumber(next.max(self.work.first_number)))
    }

    fn operation(
        &mut self,
        number: OperationNumber,
    ) -> Result<Option<OperationRecord>, StoreError> {
        Ok(self.work.operations.get(&number).cloned())
    }

    fn newest_with_key(&mut self, key: &CallerKey) -> Result<Option<OperationRecord>, StoreError> {
        Ok(self
            .work
            .operations
            .values()
            .filter(|op| op.key.as_ref() == Some(key))
            .max_by_key(|op| op.number)
            .cloned())
    }

    fn operations_on(
        &mut self,
        set: &[ConversationKey],
    ) -> Result<Vec<OperationRecord>, StoreError> {
        Ok(self
            .work
            .operations
            .values()
            .filter(|op| set.contains(&op.conversation))
            .cloned()
            .collect())
    }

    fn operations_at(
        &mut self,
        key: ConversationKey,
        generation: Generation,
    ) -> Result<Vec<OperationRecord>, StoreError> {
        let set = self.work.set_of(key);
        Ok(self
            .operations_on(&set)?
            .into_iter()
            .filter(|op| op.generation == Some(generation))
            .filter(|op| self.work.on_counter(key, op.conversation, generation))
            .collect())
    }

    fn operation_with_native_id(
        &mut self,
        id: &NativeId,
    ) -> Result<Option<OperationRecord>, StoreError> {
        Ok(self
            .work
            .operations
            .values()
            .find(|op| op.native_id.as_ref() == Some(id) || op.network_id.as_ref() == Some(id))
            .cloned())
    }

    fn in_flight(&mut self) -> Result<Vec<OperationRecord>, StoreError> {
        Ok(self
            .work
            .operations
            .values()
            .filter(|op| op.state.outcome().is_none())
            .cloned()
            .collect())
    }

    fn insert_operation(&mut self, op: &OperationRecord) -> Result<(), StoreError> {
        if self.work.operations.insert(op.number, op.clone()).is_some() {
            return Err(StoreError(format!("operation {} exists", op.number)));
        }
        self.work.record_bytes += self.work.row_bytes;
        Ok(())
    }

    fn update_operation(&mut self, op: &OperationRecord) -> Result<(), StoreError> {
        let old = self
            .work
            .operations
            .get_mut(&op.number)
            .ok_or_else(|| missing(op.number))?;
        assert_eq!(old.payload, op.payload, "an admitted payload never changes");
        assert_eq!(old.frozen, op.frozen, "frozen bytes never change");
        assert_eq!(old.identity, op.identity, "an identity never changes");
        *old = op.clone();
        Ok(())
    }

    fn insert_follow_up(
        &mut self,
        operation: OperationNumber,
        kind: &FollowUpKind,
    ) -> Result<(), StoreError> {
        let id = FollowUpId(self.work.follow_ups.len() as u64 + 1);
        let row = FollowUpRow {
            id,
            operation,
            kind: kind.clone(),
        };
        self.work.follow_ups.push((row, false));
        Ok(())
    }

    fn pending_follow_ups(&mut self) -> Result<Vec<FollowUpRow>, StoreError> {
        Ok(self
            .work
            .follow_ups
            .iter()
            .filter(|(_, done)| !done)
            .map(|(row, _)| row.clone())
            .collect())
    }

    fn follow_up_done(&mut self, id: FollowUpId, _at: Timestamp) -> Result<(), StoreError> {
        let (_, done) = self
            .work
            .follow_ups
            .iter_mut()
            .find(|(row, _)| row.id == id)
            .ok_or_else(|| missing("follow-up"))?;
        *done = true;
        Ok(())
    }
}
