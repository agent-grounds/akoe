//! Akoe's own accepted chat message, recorded in the Record transaction as an
//! `observed` row of the owner's with no generation, and placed by the cutter
//! (§AR-ledger.3, §AR-crates.1).
//!
//! The stream's records are read from the store into `akoe-units`, the cutter
//! places the message, and what it returns is written in the same
//! transaction: a seal of the open unit, a unit the message opens, and every
//! membership, once (§AR-store.2.1). With no exchange open the owner's message
//! joins none (§FS-names.1.6). A message a read already recorded keeps the
//! unit it joined then. A unit's title is the daemon's to set from its
//! opening message (§FS-interfaces.3.4); here it is left unset.

use akoe_ledger::OwnMessage;
use akoe_model::message::{Addressing, Attachments, ObservedMessage};
use akoe_model::{ConversationKey, Timestamp, UnitKey, UnitOrdinal};
use akoe_net::facts::WordsKept;
use akoe_store::{ConversationVenue, NewMessage, NewUnit, Result, StoreError, Tx, UnitId};
use akoe_units::{Cut, Message, Moment, OwnerReaction, Reading, Recorded, Stream, Unit};

/// How the account's streams are read when Akoe's own message is recorded:
/// the reading of the stream's scope and room, how far the account vouches,
/// and where its network keeps words (§FS-names.6, §AR-store.4).
#[derive(Debug, Clone)]
pub struct Cutting {
    /// The scope's start date, the room's mode and the quiet period.
    pub reading: Reading,
    /// The frontier the account vouches for; none while a keeper holds no
    /// lease, so nothing closes (§AR-overview.4.1).
    pub vouched: Option<Timestamp>,
    /// Where the network keeps a message's words.
    pub words: WordsKept,
}

/// Records `own` and returns the unit it joined, if any.
pub(super) fn record(
    tx: &Tx<'_>,
    cutting: Option<&Cutting>,
    now: Timestamp,
    own: &OwnMessage,
) -> Result<Option<UnitKey>> {
    let conv = tx.conversation_known(own.conversation)?;
    let ConversationVenue::Stream(stream) = conv.venue else {
        return Err(StoreError::Conflict("only a stream's message is cut"));
    };
    // Loaded before the row is written, so the cutter meets the message as new.
    let loaded = load(tx, own.conversation)?;
    let words = cutting.map_or(WordsKept::Record, |c| c.words);
    let message = ObservedMessage {
        native_id: own.native_id.clone(),
        author: own.author.clone(),
        author_name: None,
        sent_at: own.sent_at,
        received_at: None,
        words: own.words.clone(),
        attachments: Attachments::Known(Vec::new()),
        addressing: Addressing::default(),
        task: None,
        thread_mark: None,
        recipients: None,
    };
    let recorded = tx.record_accepted_message(
        own.operation,
        own.conversation,
        None,
        &NewMessage {
            message: &message,
            mine: true,
            addresses_owner: false,
            keep_words: words == WordsKept::Record,
        },
    )?;
    if words == WordsKept::Cache && recorded.new {
        tx.put_chat_cache(recorded.id, own.words.as_deref(), &message.attachments)?;
    }
    if !recorded.new {
        // A read recorded it first; its membership stands (§AR-store.2.1).
        return match tx.message_unit(recorded.id)? {
            Some(unit) => tx.unit_key(unit),
            None => Ok(None),
        };
    }
    // The outcome is recorded whatever the cut: a message it cannot place joins nothing.
    let (cutting, mut stream_records) = match (cutting, loaded) {
        (Some(cutting), Ok(records)) => (cutting, records),
        (None, _) => {
            tracing::warn!(
                op = own.operation.0,
                "own message recorded with no reading to cut it"
            );
            return Ok(None);
        }
        (Some(_), Err(_)) => {
            tracing::warn!(
                op = own.operation.0,
                "own message recorded on a stream that does not load"
            );
            return Ok(None);
        }
    };
    let cut = stream_records.record(
        Message {
            id: own.native_id.clone(),
            at: own.sent_at,
            mine: true,
            addresses_owner: false,
            task: None,
            task_since: None,
            in_thread: false,
        },
        &cutting.reading,
        Moment::new(now, cutting.vouched),
    );
    tracing::info!(
        op = own.operation.0,
        placed = cut.placement.word(),
        "own message cut"
    );
    apply(tx, own.conversation, &cut)?;
    Ok(cut
        .joins
        .iter()
        .find(|j| j.message == own.native_id)
        .map(|j| UnitKey::new(stream.clone(), j.unit)))
}

/// The stream's records as the cutter reads them, or why they do not load.
pub(crate) fn load(
    tx: &Tx<'_>,
    key: ConversationKey,
) -> Result<std::result::Result<Stream, StoreError>> {
    let units: Vec<Unit> = tx
        .units_of(key)?
        .into_iter()
        .map(|u| Unit {
            ordinal: u.ordinal,
            kind: u.kind,
            opened_at: u.opened_at,
            mode: u.mode,
            scope: u.scope,
            seal: u.seal,
        })
        .collect();
    let ordinals: Vec<(UnitId, UnitOrdinal)> = tx
        .units_of(key)?
        .into_iter()
        .map(|u| (u.id, u.ordinal))
        .collect();
    let mut members = tx.messages_of(key)?;
    members.sort_by_key(|m| m.seq);
    let mut reactions = Vec::new();
    let mut messages = Vec::new();
    for m in members {
        reactions.extend(
            m.reactions
                .iter()
                .filter(|r| r.mine)
                .map(|r| OwnerReaction {
                    on: m.native_id.clone(),
                    emoji: r.emoji.clone(),
                    at: r.added_at,
                }),
        );
        let unit = m
            .unit
            .and_then(|id| ordinals.iter().find(|(u, _)| *u == id).map(|(_, n)| *n));
        messages.push(Recorded {
            message: Message {
                id: m.native_id,
                at: m.sent_at,
                mine: m.mine,
                addresses_owner: m.addresses_owner,
                task: m.task,
                task_since: None,
                in_thread: false,
            },
            unit,
        });
    }
    Ok(Stream::load(units, messages, reactions)
        .map_err(|_| StoreError::Corrupt("the stream's units")))
}

/// Writes what the cutter returned: the seal, the opened unit, the joins.
pub(crate) fn apply(tx: &Tx<'_>, key: ConversationKey, cut: &Cut) -> Result<()> {
    let unit_of = |n: UnitOrdinal| -> Result<UnitId> {
        tx.units_of(key)?
            .into_iter()
            .find(|u| u.ordinal == n)
            .map(|u| u.id)
            .ok_or(StoreError::Conflict(
                "the cutter names a unit the stream lacks",
            ))
    };
    if let Some(sealed) = &cut.sealed {
        tx.seal_unit(unit_of(sealed.unit)?, sealed.seal)?;
    }
    if let Some(opened) = &cut.opened {
        let opening = match cut.joins.first() {
            Some(j) => tx.observed_id(key, &j.message)?,
            None => None,
        };
        tx.open_unit(
            key,
            &NewUnit {
                kind: opened.kind,
                opened_at: opened.opened_at,
                scope: opened.scope.clone(),
                mode: opened.mode,
                title: None,
                title_from: opening,
            },
        )?;
    }
    for join in &cut.joins {
        let message = tx
            .observed_id(key, &join.message)?
            .ok_or(StoreError::Conflict(
                "the cutter joins a message the stream lacks",
            ))?;
        tx.join_unit(message, unit_of(join.unit)?)?;
    }
    Ok(())
}
