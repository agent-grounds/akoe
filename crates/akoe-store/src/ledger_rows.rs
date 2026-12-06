//! The operation rows as `akoe-ledger` writes them, and the reads its store
//! trait makes that no other caller needs (§AR-ledger, §AR-store.3).
//!
//! The rules are the ledger's; the daemon implements its store trait over
//! these calls, which write what the ledger decided as it stands. They refuse
//! only what would break the record: an operation's payload, frozen bytes and
//! identity never change, and its state moves only as the model allows
//! (§AR-ledger.1). Each write stamps the observation sequence its fact needs,
//! so `wait` and the Stale step see it (§AR-rpc.2, §AR-ledger.2 step 5).

use akoe_model::mail::{MailHeaders, MailIndexRow};
use akoe_model::payload::Identity;
use akoe_model::{
    ConversationKey, Generation, NativeId, OperationNumber, Timestamp, UnitKey, UnitOrdinal,
};
use rusqlite::{OptionalExtension, params};

use crate::codec::{J, S, T, W, i, ot, u, u32_of};
use crate::conversation::ConversationVenue;
use crate::error::{Result, StoreError};
use crate::members::MemberRecord;
use crate::operation::OperationRecord;
use crate::store::Tx;
use crate::unit::{UnitId, is_unique_violation};

/// The newest message of a mail merge set, which a reply answers
/// (§AR-networks.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewestMail {
    /// Its headers: its mail index row's, or the frozen bytes' of Akoe's own
    /// accepted operation no read has shown yet.
    Headers(MailHeaders),
    /// A message the mail index holds no row of, as after the cache was
    /// deleted: its native id, whose headers are fetched from the server.
    Unindexed(NativeId),
}

impl Tx<'_> {
    /// Sets the generation of `key`'s merge set, on its canonical
    /// conversation, in the fact's transaction (§AR-ledger.5).
    pub fn set_generation(&self, key: ConversationKey, to: Generation) -> Result<()> {
        let canonical = self.canonical(key)?;
        self.conn().execute(
            "UPDATE conversation SET generation = ?1 WHERE key = ?2",
            params![i(to.0), i(canonical.0)],
        )?;
        Ok(())
    }

    /// The number the next operation takes: one past the highest ever issued
    /// on this account, so no number is reused (§AR-ledger.1).
    pub fn next_operation_number(&self) -> Result<OperationNumber> {
        let n: i64 = self.conn().query_row(
            "SELECT MAX(COALESCE((SELECT seq FROM sqlite_sequence WHERE name = 'operation'), 0),
                        COALESCE((SELECT MAX(number) FROM operation), 0)) + 1",
            [],
            |r| r.get(0),
        )?;
        Ok(OperationNumber(u(n)))
    }

    /// Inserts an operation as the ledger built it, under its own number,
    /// with its identity kept beside the hash; one live operation per caller
    /// key (§AR-ledger.2 step 8, §AR-store.3).
    pub fn insert_operation(&self, op: &OperationRecord) -> Result<()> {
        let identity = op.payload.as_ref().map(Identity::of);
        if identity
            .as_ref()
            .is_some_and(|id| id.hash() != op.identity_hash)
        {
            return Err(StoreError::Conflict(
                "an operation's identity hash is its payload's",
            ));
        }
        let seq = self.next_seq()?;
        let outcome_seq = self.seq_if(op.state.outcome().is_some())?;
        let advanced_seq = self.seq_if(op.advanced.is_some())?;
        let finding = op.finding.as_ref();
        let inserted = self.conn().execute(
            "INSERT INTO operation (number, kind, state, admitted_at, attempting_at, outcome_at,
                 conversation, generation, caller_key, unit, identity, identity_hash, payload,
                 frozen, native_id, network_id, uid, project, diagnosis, finding, finding_at,
                 finding_by, evidence, advanced, advanced_seq, seq, outcome_seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27)",
            params![
                i(op.number.0),
                W(op.kind),
                W(op.state),
                T(op.admitted_at),
                ot(op.attempting_at),
                ot(op.outcome_at),
                i(op.conversation.0),
                op.generation.map(|g| i(g.0)),
                op.caller_key.as_ref().map(S),
                op.unit.map(|n| i(n.0)),
                identity.as_ref().map(Identity::as_bytes),
                op.identity_hash.0.as_slice(),
                op.payload.as_ref().map(J),
                op.frozen.as_deref(),
                op.native_id.as_ref().map(S),
                op.network_id.as_ref().map(S),
                op.uid,
                op.project.as_ref().map(S),
                op.diagnosis,
                finding.map(|f| W(f.finding)),
                finding.map(|f| T(f.at)),
                finding.map(|f| f.by_uid),
                finding.and_then(|f| f.evidence.as_deref()),
                op.advanced.map(|g| i(g.0)),
                advanced_seq,
                seq,
                outcome_seq,
            ],
        );
        match inserted {
            Err(e) if is_unique_violation(&e) => Err(StoreError::Conflict(
                "the number or the caller key names an operation already",
            )),
            r => {
                r?;
                tracing::info!(
                    conv = op.conversation.0,
                    op = op.number.0,
                    "operation admitted"
                );
                Ok(())
            }
        }
    }

    /// Rewrites what the ledger moves on an operation: its state and the time
    /// of each, its ids, diagnosis, finding, unit and the generation it
    /// advanced to. Its payload, frozen bytes and identity never change, and
    /// a state moves only as the model allows (§AR-ledger.1, §FS-sending.9).
    pub fn rewrite_operation(&self, op: &OperationRecord) -> Result<()> {
        let old = self.operation_known(op.number)?;
        if old.payload != op.payload
            || old.frozen != op.frozen
            || old.identity_hash != op.identity_hash
        {
            return Err(StoreError::Conflict(
                "an operation's payload, bytes and identity never change",
            ));
        }
        if old.state != op.state && !old.state.can_become(op.state) {
            return Err(StoreError::State {
                operation: op.number,
                state: old.state,
                finding: old.found(),
            });
        }
        let outcome_seq =
            self.seq_if(old.state.outcome().is_none() && op.state.outcome().is_some())?;
        let advanced_seq = self.seq_if(old.advanced.is_none() && op.advanced.is_some())?;
        let finding = op.finding.as_ref();
        self.conn().execute(
            "UPDATE operation SET state = ?1, attempting_at = ?2, outcome_at = ?3,
                 generation = ?4, unit = ?5, native_id = ?6, network_id = ?7, diagnosis = ?8,
                 finding = ?9, finding_at = ?10, finding_by = ?11, evidence = ?12,
                 advanced = ?13, outcome_seq = COALESCE(?14, outcome_seq),
                 advanced_seq = COALESCE(?15, advanced_seq)
             WHERE number = ?16",
            params![
                W(op.state),
                ot(op.attempting_at),
                ot(op.outcome_at),
                op.generation.map(|g| i(g.0)),
                op.unit.map(|n| i(n.0)),
                op.native_id.as_ref().map(S),
                op.network_id.as_ref().map(S),
                op.diagnosis,
                finding.map(|f| W(f.finding)),
                finding.map(|f| T(f.at)),
                finding.map(|f| f.by_uid),
                finding.and_then(|f| f.evidence.as_deref()),
                op.advanced.map(|g| i(g.0)),
                outcome_seq,
                advanced_seq,
                i(op.number.0),
            ],
        )?;
        tracing::info!(conv = op.conversation.0, op = op.number.0, state = %op.state, "operation moved");
        Ok(())
    }

    /// The newest operation whose assigned native id or returned network id
    /// is `id`, on any conversation (§AR-ledger.5).
    pub fn operation_by_native_id(&self, id: &NativeId) -> Result<Option<OperationRecord>> {
        Ok(self
            .operations_where("native_id = ?1 OR network_id = ?1", [S(id)])?
            .pop())
    }

    /// Every operation still `admitted` or `attempting`, which recovery
    /// settles (§AR-ledger.4).
    pub fn in_flight_operations(&self) -> Result<Vec<OperationRecord>> {
        self.operations_where("state IN ('admitted', 'attempting')", [])
    }

    /// The first `observed` row of the message `id` on the account: its
    /// conversation, and the generation it advanced to, none where it
    /// advanced nothing (§AR-store.2).
    pub fn observed_native(
        &self,
        id: &NativeId,
    ) -> Result<Option<(ConversationKey, Option<Generation>)>> {
        let row: Option<(i64, Option<i64>)> = self
            .conn()
            .query_row(
                "SELECT conversation, generation FROM observed WHERE native_id = ?1
                 ORDER BY id LIMIT 1",
                [S(id)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.map(|(c, g)| (ConversationKey(u(c)), g.map(|g| Generation(u(g))))))
    }

    /// The unit `<stream>~<n>` names, if the record holds it (§FS-names.1.5).
    pub fn stream_unit(&self, key: &UnitKey) -> Result<Option<UnitId>> {
        let venue = ConversationVenue::Stream(key.stream().clone());
        let Some(conv) = self.find_venue(&venue)? else {
            return Ok(None);
        };
        let id: Option<i64> = self
            .conn()
            .query_row(
                "SELECT id FROM unit WHERE conversation = ?1 AND ordinal = ?2",
                params![i(conv.0), i64::from(key.ordinal().get())],
                |r| r.get(0),
            )
            .optional()?;
        Ok(id.map(|n| UnitId(u(n))))
    }

    /// A stream unit's key, `<stream>~<n>`; none for a thread's unit, whose
    /// id is its conversation's (§FS-names.1.5).
    pub fn unit_key(&self, unit: UnitId) -> Result<Option<UnitKey>> {
        let (conv, ordinal): (i64, i64) = self.conn().query_row(
            "SELECT conversation, ordinal FROM unit WHERE id = ?1",
            [i(unit.0)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let rec = self.conversation_known(ConversationKey(u(conv)))?;
        let ordinal =
            UnitOrdinal::new(u32_of(ordinal)).ok_or(StoreError::Corrupt("unit.ordinal"))?;
        Ok(match rec.venue {
            ConversationVenue::Stream(s) => Some(UnitKey::new(s, ordinal)),
            _ => None,
        })
    }

    /// The message a reply in `key`'s merge set answers: the newest by its
    /// place (§AR-forge.2.1) of those not known gone from the server, as an
    /// answer shows none of those (§FS-record.6.3), Akoe's own accepted
    /// operation no read has shown yet included, placed by the `Date` its
    /// frozen bytes carry, as `date_of` reads it, or else by its acceptance
    /// time. Its headers come from the mail index, or from that operation's
    /// frozen bytes; where the index lacks the newest message's row, its
    /// native id, whose headers the actor fetches (§AR-networks.4). Of its
    /// rows, the one `speaks` picks gives them: the copy a read reports the
    /// message from, so a list's copy in another folder never addresses the
    /// reply; where it picks none, the actor fetches too (§AR-networks.4.1).
    /// The ledger and the actor both ask this one call, so the headers
    /// fetched are always the newest message's.
    pub fn newest_mail(
        &self,
        key: ConversationKey,
        date_of: &dyn Fn(&[u8]) -> Option<Timestamp>,
        speaks: &dyn Fn(&[MailIndexRow]) -> Option<&MailIndexRow>,
    ) -> Result<Option<NewestMail>> {
        let mut observed: Option<MemberRecord> = None;
        for m in self.messages_of(key)? {
            if observed
                .as_ref()
                .is_none_or(|o| m.mail_place() > o.mail_place())
                && !self.mail_gone(&m.native_id)?
            {
                observed = Some(m);
            }
        }
        let own = self
            .accepted_unshown(key)?
            .into_iter()
            .filter_map(|op| {
                let frozen = op.frozen?;
                let at = date_of(&frozen).or(op.outcome_at)?;
                let id = op
                    .native_id
                    .map(|n| n.as_str().to_owned())
                    .unwrap_or_default();
                Some((at, id, frozen))
            })
            .max_by(|(a, x, _), (b, y, _)| (a, x).cmp(&(b, y)));
        if let Some((at, id, frozen)) = own
            && observed
                .as_ref()
                .is_none_or(|m| (at, id.as_str()) > m.mail_place())
        {
            return Ok(Some(NewestMail::Headers(crate::frozen::mail_headers(
                &frozen,
            ))));
        }
        let Some(m) = observed else {
            return Ok(None);
        };
        let rows = self.mail_rows_of(&m.native_id)?;
        Ok(Some(match speaks(&rows) {
            Some(row) => NewestMail::Headers(row.headers.clone()),
            None => NewestMail::Unindexed(m.native_id),
        }))
    }

    fn seq_if(&self, stamp: bool) -> Result<Option<i64>> {
        if stamp {
            self.next_seq().map(Some)
        } else {
            Ok(None)
        }
    }
}
