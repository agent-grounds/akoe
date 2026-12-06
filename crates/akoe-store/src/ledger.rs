//! The ledger's writes: admit, freeze, mark, record, recover, resolve, and the
//! follow-ups an accepted operation owes (§AR-store.3, §AR-ledger).
//!
//! The rules live in `akoe-ledger`; these calls are its transactions' writes,
//! and each refuses a change the operation's state does not allow, so an
//! outcome is never changed (§AR-ledger.1). Whether an acceptance or a finding
//! advances the generation is the ledger's to decide too (§AR-ledger.5): these
//! calls record the generation they are given. The ledger is record: an
//! identity reset, a retirement and a purge leave it untouched.

use akoe_model::payload::{Identity, Payload};
use akoe_model::{
    CallerKey, ConversationKey, Finding, Generation, NativeId, OperationKind, OperationNumber,
    OperationState, Outcome, ProjectName, Timestamp,
};
use rusqlite::params;

use crate::codec::{J, S, T, W, i};
use crate::error::{Result, StoreError};
use crate::store::Tx;
use crate::unit::UnitId;

/// An operation to admit (§AR-ledger.2 step 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewOperation {
    /// Reply or send.
    pub kind: OperationKind,
    /// The conversation it goes into.
    pub conversation: ConversationKey,
    /// The descriptor's generation, for a reply or a `--reply-to` send.
    pub generation: Option<Generation>,
    /// A send's caller key.
    pub caller_key: Option<CallerKey>,
    /// The unit whose descriptor it came through: its conversation's newest
    /// when it was admitted.
    pub unit: Option<UnitId>,
    /// The payload, frozen now.
    pub payload: Payload,
    /// The caller's uid.
    pub uid: u32,
    /// The `--as` project.
    pub project: Option<ProjectName>,
    /// When it was admitted.
    pub at: Timestamp,
}

/// An operation recovery moved, with the state it moved to (§AR-ledger.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recovered {
    /// The operation.
    pub number: OperationNumber,
    /// `unknown` for one marked, `rejected` for one only admitted.
    pub state: OperationState,
}

impl Tx<'_> {
    /// Inserts an operation as `admitted`, with its identity and the hash
    /// kept beside it, and returns its number.
    pub fn admit(&self, op: &NewOperation) -> Result<OperationNumber> {
        let identity = Identity::of(&op.payload);
        let seq = self.next_seq()?;
        let inserted = self.conn().execute(
            "INSERT INTO operation (kind, state, admitted_at, conversation, generation,
                                    caller_key, unit, identity, identity_hash, payload, uid,
                                    project, seq)
             VALUES (?1, 'admitted', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                W(op.kind),
                T(op.at),
                i(op.conversation.0),
                op.generation.map(|g| i(g.0)),
                op.caller_key.as_ref().map(S),
                op.unit.map(|u| i(u.0)),
                identity.as_bytes(),
                identity.hash().0.as_slice(),
                J(&op.payload),
                op.uid,
                op.project.as_ref().map(S),
                seq,
            ],
        );
        match inserted {
            Err(e) if crate::unit::is_unique_violation(&e) => {
                // §AR-store.3: one live operation per caller key.
                return Err(StoreError::Conflict(
                    "the caller key names a live operation",
                ));
            }
            r => r?,
        };
        let number = OperationNumber(crate::codec::u(self.conn().last_insert_rowid()));
        tracing::info!(
            conv = op.conversation.0,
            op = number.0,
            "operation admitted"
        );
        Ok(number)
    }

    /// Stores the frozen bytes the adapter rendered and the native id it
    /// assigned, in the admission transaction.
    pub fn freeze(
        &self,
        number: OperationNumber,
        bytes: &[u8],
        native: Option<&NativeId>,
    ) -> Result<()> {
        self.expect_state(number, OperationState::Admitted)?;
        self.conn().execute(
            "UPDATE operation SET frozen = ?1, native_id = ?2 WHERE number = ?3",
            params![bytes, native.map(S), i(number.0)],
        )?;
        Ok(())
    }

    /// Sets a chat send's unit: the one its accepted message joined.
    pub fn set_operation_unit(&self, number: OperationNumber, unit: UnitId) -> Result<()> {
        self.operation_known(number)?;
        self.conn().execute(
            "UPDATE operation SET unit = ?1 WHERE number = ?2",
            params![i(unit.0), i(number.0)],
        )?;
        Ok(())
    }

    /// The mark: `admitted` becomes `attempting` (§AR-ledger.3 step 1).
    pub fn mark_attempting(&self, number: OperationNumber, at: Timestamp) -> Result<()> {
        self.move_state(number, OperationState::Attempting)?;
        self.conn().execute(
            "UPDATE operation SET state = 'attempting', attempting_at = ?1 WHERE number = ?2",
            params![T(at), i(number.0)],
        )?;
        Ok(())
    }

    /// The record: writes the outcome and the network's id (§AR-ledger.3 step
    /// 3), and `advanced`, the generation the ledger advanced the conversation
    /// to for an acceptance, or none where it advanced nothing (§AR-ledger.5).
    pub fn record_outcome(
        &self,
        number: OperationNumber,
        outcome: Outcome,
        network_id: Option<&NativeId>,
        diagnosis: Option<&str>,
        at: Timestamp,
        advanced: Option<Generation>,
    ) -> Result<()> {
        let state = OperationState::from(outcome);
        let op = self.move_state(number, state)?;
        if advanced.is_some() && outcome != Outcome::Accepted {
            return Err(StoreError::Conflict("only an acceptance advances"));
        }
        let seq = self.next_seq()?;
        self.conn().execute(
            "UPDATE operation SET state = ?1, outcome_at = ?2, network_id = ?3, diagnosis = ?4,
                                  outcome_seq = ?5
             WHERE number = ?6",
            params![
                W(state),
                T(at),
                network_id.map(S),
                diagnosis,
                seq,
                i(number.0)
            ],
        )?;
        self.note_advanced(number, op.conversation, advanced)?;
        tracing::info!(conv = op.conversation.0, op = number.0, outcome = %outcome, "outcome recorded");
        Ok(())
    }

    /// Recovery before the sockets open, in one transaction: `attempting`
    /// becomes `unknown` and `admitted` becomes `rejected`, each with its
    /// diagnosis; a pending follow-up stays pending (§AR-ledger.4).
    pub fn recover(&self, at: Timestamp) -> Result<Vec<Recovered>> {
        let mut out = Vec::new();
        for op in self.operations_where("state IN ('admitted', 'attempting')", [])? {
            let Some((state, why)) = op.state.recovered() else {
                continue;
            };
            let seq = self.next_seq()?;
            self.conn().execute(
                "UPDATE operation SET state = ?1, outcome_at = ?2, diagnosis = ?3, outcome_seq = ?4
                 WHERE number = ?5",
                params![W(state), T(at), why, seq, i(op.number.0)],
            )?;
            out.push(Recovered {
                number: op.number,
                state,
            });
        }
        tracing::info!(moved = out.len(), "ledger recovered");
        Ok(out)
    }

    /// Records a person's finding on an `unknown` operation with no finding,
    /// with the evidence it was made on, and `advanced`, the generation the
    /// ledger advanced the conversation to for a `sent`, or none
    /// (§AR-ledger.5, §AR-ledger.6).
    pub fn resolve(
        &self,
        number: OperationNumber,
        finding: Finding,
        by_uid: u32,
        evidence: Option<&str>,
        at: Timestamp,
        advanced: Option<Generation>,
    ) -> Result<()> {
        let op = self.operation_known(number)?;
        if op.state != OperationState::Unknown || op.finding.is_some() {
            return Err(StoreError::State {
                operation: number,
                state: op.state,
                finding: op.found(),
            });
        }
        if advanced.is_some() && finding != Finding::Sent {
            return Err(StoreError::Conflict("only a finding of sent advances"));
        }
        self.conn().execute(
            "UPDATE operation SET finding = ?1, finding_at = ?2, finding_by = ?3, evidence = ?4
             WHERE number = ?5",
            params![W(finding), T(at), by_uid, evidence, i(number.0)],
        )?;
        self.note_advanced(number, op.conversation, advanced)?;
        tracing::info!(conv = op.conversation.0, op = number.0, finding = %finding, "resolved");
        Ok(())
    }

    /// Records on the operation the generation the ledger advanced its
    /// conversation to, which must be the conversation's now.
    fn note_advanced(
        &self,
        number: OperationNumber,
        key: ConversationKey,
        advanced: Option<Generation>,
    ) -> Result<()> {
        let Some(g) = advanced else {
            return Ok(());
        };
        if self.generation(key)? != g {
            return Err(StoreError::Conflict(
                "an operation records the generation it advanced its conversation to",
            ));
        }
        let seq = self.next_seq()?;
        self.conn().execute(
            "UPDATE operation SET advanced = ?1, advanced_seq = ?2 WHERE number = ?3",
            params![i(g.0), seq, i(number.0)],
        )?;
        Ok(())
    }

    fn expect_state(&self, number: OperationNumber, state: OperationState) -> Result<()> {
        let op = self.operation_known(number)?;
        if op.state == state {
            Ok(())
        } else {
            Err(StoreError::State {
                operation: number,
                state: op.state,
                finding: op.found(),
            })
        }
    }

    fn move_state(
        &self,
        number: OperationNumber,
        next: OperationState,
    ) -> Result<crate::OperationRecord> {
        let op = self.operation_known(number)?;
        if op.state.can_become(next) {
            Ok(op)
        } else {
            Err(StoreError::State {
                operation: number,
                state: op.state,
                finding: op.found(),
            })
        }
    }
}
