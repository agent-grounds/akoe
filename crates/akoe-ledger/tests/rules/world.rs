//! What the network does to the record between requests, written the way the
//! actor writes an observation: in one transaction, through the ledger's
//! generation rules (§AR-ledger.5, §AR-store.2).

use akoe_ledger::generation::{
    merge_found, message_observed, revision_observed, tombstone_observed,
};
use akoe_ledger::{GenerationFact, LedgerStore, LedgerTx, ObservedRow, OperationRecord};
use akoe_model::mail::MailHeaders;
use akoe_model::{
    ConversationKey, Generation, NativeId, OperationNumber, StreamId, Timestamp, UnitKey,
    UnitOrdinal,
};

use crate::memory::{MemoryStore, mail_thread};
use crate::state::Conv;

/// A timestamp from RFC 3339.
pub fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

/// A native id.
pub fn id(s: &str) -> NativeId {
    s.parse().unwrap()
}

/// Unit `n` of `stream`.
pub fn unit(stream: &str, n: u32) -> UnitKey {
    UnitKey::new(stream.parse().unwrap(), UnitOrdinal::new(n).unwrap())
}

/// The supplier's newest message's headers, as the mail index holds them.
pub fn supplier_headers() -> MailHeaders {
    MailHeaders {
        message_id: Some(id("<h@supplier.example.org>")),
        subject: Some("Order 12".into()),
        from: vec!["orders@supplier.example.org".into()],
        to: vec!["owner@example.org".into()],
        cc: vec!["sales@supplier.example.org".into()],
        ..MailHeaders::default()
    }
}

impl MemoryStore {
    /// A mail thread the index holds headers for, at generation 0.
    pub fn mail_thread(&mut self) -> ConversationKey {
        let key = ConversationKey(self.state.conversations.len() as u64 + 17);
        let mut conv = mail_thread(key, None);
        conv.headers = Some(supplier_headers());
        self.state.conversations.insert(key, conv);
        key
    }

    /// A mail thread at `generation`, moved there by the supplier's messages.
    pub fn thread_at(&mut self, generation: u64) -> ConversationKey {
        let key = self.mail_thread();
        for n in 1..=generation {
            let at = Timestamp::from_unix_nanos(1_790_000_000_000_000_000 + i128::from(n) * 1_000)
                .unwrap();
            self.observe_at(
                key,
                &format!("<m{n}.{}@supplier.example.org>", key.get()),
                at,
            );
        }
        key
    }

    /// A stream with its first unit open.
    pub fn stream(&mut self, stream: &str) -> ConversationKey {
        let key = ConversationKey(self.state.conversations.len() as u64 + 22);
        let id: StreamId = stream.parse().unwrap();
        self.state.conversations.insert(
            key,
            Conv {
                generation: Generation::ZERO,
                reported: id.clone().into(),
                stream: Some(id),
                newest_unit: Some(unit(stream, 1)),
                headers: None,
                aliases: vec![],
                labels: vec![],
            },
        );
        key
    }

    /// The stream's unit `n` opens and carries the live descriptor.
    pub fn open_unit(&mut self, key: ConversationKey, n: u32) {
        let conv = self.state.conversations.get_mut(&key).unwrap();
        let stream = conv.stream.clone().unwrap();
        conv.newest_unit = Some(unit(stream.as_str(), n));
    }

    /// A supplier's message, words not kept, as on mail.
    pub fn observe_at(&mut self, key: ConversationKey, native: &str, at: Timestamp) {
        self.observe(key, native, "orders@supplier.example.org", at, None, None);
    }

    /// A message observed: the generation it advanced to, if any.
    pub fn observe(
        &mut self,
        key: ConversationKey,
        native: &str,
        author: &str,
        at: Timestamp,
        words: Option<&str>,
        unit: Option<UnitKey>,
    ) -> Option<Generation> {
        let native_id = id(native);
        let mut tx = self.begin().unwrap();
        let generation = message_observed(&mut tx, key, &native_id).unwrap();
        if let Some(g) = generation {
            let fact = GenerationFact::Message {
                native_id: native_id.clone(),
                author: author.parse().unwrap(),
                unit,
                at,
                words: words.map(str::to_owned),
            };
            tx.work.facts.push((key, g, fact));
        }
        let row = ObservedRow {
            conversation: key,
            generation,
        };
        tx.work.observed.entry(native_id).or_insert(row);
        tx.commit().unwrap();
        generation
    }

    /// An edit of a message in `unit`, with its new words.
    pub fn revise(
        &mut self,
        key: ConversationKey,
        author: &str,
        at: Timestamp,
        words: &str,
        unit: Option<UnitKey>,
    ) -> Generation {
        let mut tx = self.begin().unwrap();
        let g = revision_observed(&mut tx, key).unwrap();
        let fact = GenerationFact::Revision {
            author: author.parse().unwrap(),
            unit,
            at,
            words: Some(words.into()),
        };
        tx.work.facts.push((key, g, fact));
        tx.commit().unwrap();
        g
    }

    /// A deletion of a message in `unit`, with the network's deletion text.
    pub fn delete(
        &mut self,
        key: ConversationKey,
        author: &str,
        at: Timestamp,
        text: Option<&str>,
        unit: Option<UnitKey>,
    ) -> Generation {
        let mut tx = self.begin().unwrap();
        let g = tombstone_observed(&mut tx, key).unwrap();
        let fact = GenerationFact::Tombstone {
            author: author.parse().unwrap(),
            unit,
            at,
            deletion_text: text.map(str::to_owned),
        };
        tx.work.facts.push((key, g, fact));
        tx.commit().unwrap();
        g
    }

    /// Two threads found to be one: the merge row and its generation.
    pub fn merge(&mut self, a: ConversationKey, b: ConversationKey, at: Timestamp) -> Generation {
        let mut tx = self.begin().unwrap();
        let g = merge_found(&mut tx, a, b).unwrap();
        let other = tx.work.conversations[&a.max(b)].reported.clone();
        tx.work.merges.push((a, b, g));
        let fact = GenerationFact::Merge {
            other,
            found_at: at,
        };
        tx.work.facts.push((a.min(b), g, fact));
        tx.commit().unwrap();
        g
    }

    /// The set's generation.
    pub fn generation(&self, key: ConversationKey) -> Generation {
        let canonical = self.state.set_of(key)[0];
        self.state.conversations[&canonical].generation
    }

    /// One operation.
    pub fn op(&self, n: u64) -> &OperationRecord {
        &self.state.operations[&OperationNumber(n)]
    }
}
