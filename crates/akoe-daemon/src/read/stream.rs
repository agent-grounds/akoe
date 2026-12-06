//! A stream's new messages cut into units in the transaction that records
//! them, and its open unit sealed as far as the account vouches
//! (§AR-overview.4.1, §FS-names.1.5, §FS-names.1.6).
//!
//! The rules are `akoe-units`' alone (§AR-crates.1): the stream's records are
//! loaded once per transaction, each message first observed is placed in
//! recording order, and what the cutter returns is written with the record. A
//! unit opened here takes its title from its opening message, fixed from then
//! on but for that message's edits (§FS-interfaces.3.4). How a stream is read
//! comes from the scope that holds it now (§FS-record.7.1, §FS-names.6), for
//! a message a read observed and for Akoe's own accepted one alike
//! ([`cutting`], §AR-ledger.3).

use akoe_config::scopes::VenueRef;
use akoe_model::message::{ObservedMessage, Reaction, TaskState};
use akoe_model::{ConversationKey, PersonId, Room, StreamId, UnitOrdinal};
use akoe_net::facts::WordsKept;
use akoe_store::{ConversationVenue, StoreError, Tx, UnitId};
use akoe_units::{Moment, Owner, Reading, Sealed, Stream};

use super::{keeper, title};
use crate::actor::AccountCtx;
use crate::ledger_store::{Cutting, apply_cut, load_stream};

/// How the account's configuration reads `stream` now: through the scope
/// that holds it, or held by none (§FS-record.7, §FS-names.6), with the quiet
/// the account sets (§FS-names.1.5.1).
pub fn reading(account: &akoe_config::Account, stream: &StreamId, room: Option<&Room>) -> Reading {
    let venue = match room {
        Some(r) => VenueRef::Room(r),
        None => VenueRef::Direct(stream),
    };
    let split = account.sources.len() > 1;
    let mut reading = match account.source_holding(venue) {
        Some(source) => Reading::of_scope(&source.scope, split, stream, room),
        None => Reading::direct().unheld(),
    };
    if let Some(quiet) = account.quiet() {
        reading.quiet = quiet;
    }
    reading
}

/// How Akoe's own accepted message in `key` is cut, where `key` is a stream:
/// the reading of the scope that holds it now, the frontier the account
/// vouches for and where its network keeps words; none on a mail thread
/// (§AR-ledger.3, §AR-overview.4.1, §FS-names.6).
pub fn cutting(ctx: &mut AccountCtx, key: ConversationKey) -> Result<Option<Cutting>, StoreError> {
    let vouched = keeper::moment(ctx).vouched;
    let words = ctx.facts.as_ref().map_or(WordsKept::Record, |f| f.words);
    let tx = ctx.store.read()?;
    let conv = tx.conversation_known(key)?;
    let ConversationVenue::Stream(id) = conv.venue else {
        return Ok(None);
    };
    Ok(Some(Cutting {
        reading: reading(&ctx.config, &id, conv.room.as_ref()),
        vouched,
        words,
    }))
}

/// One stream's cutter for one transaction.
pub struct Cutter {
    key: ConversationKey,
    stream: Stream,
    reading: Reading,
    moment: Moment,
    owner: Owner,
    name: Option<String>,
    id: StreamId,
}

impl Cutter {
    /// Loads `key`'s stream, or none where it does not load, which leaves its
    /// new messages with no unit rather than fail the record (§AR-store.2.1).
    pub fn load(
        tx: &Tx<'_>,
        account: &akoe_config::Account,
        owner: &[PersonId],
        key: ConversationKey,
        name: Option<String>,
        moment: Moment,
    ) -> Result<Option<Self>, StoreError> {
        let conv = tx.conversation_known(key)?;
        let ConversationVenue::Stream(id) = conv.venue else {
            return Ok(None);
        };
        let Ok(stream) = load_stream(tx, key)? else {
            tracing::warn!(
                conv = key.0,
                "a stream's records do not load: nothing is cut"
            );
            return Ok(None);
        };
        let name = name.or_else(|| conv.room.as_ref().map(Room::to_string));
        Ok(Some(Self {
            key,
            stream,
            reading: reading(account, &id, conv.room.as_ref()),
            moment,
            owner: Owner::new(owner.to_vec()),
            name,
            id,
        }))
    }

    /// Places a message first observed, writing its seal, its unit and its
    /// joins, and the title of a unit it opened.
    pub fn place(
        &mut self,
        tx: &Tx<'_>,
        m: &ObservedMessage,
        mine: bool,
    ) -> Result<(), StoreError> {
        let mut message = self.owner.message(m);
        message.mine = mine;
        let cut = self.stream.record(message, &self.reading, self.moment);
        apply_cut(tx, self.key, &cut)?;
        if let Some(opened) = &cut.opened {
            self.title(tx, opened.ordinal)?;
        }
        Ok(())
    }

    /// The owner's reaction, which the close rule reads (§FS-names.1.5).
    pub fn react(&mut self, r: &Reaction) {
        self.stream.react(r, &self.owner);
    }

    /// A native task's state as a read reports it. The network gives no time
    /// for it, so a resolution's close is dated at the quiet's end, never
    /// when Akoe noticed it (§FS-names.1.5.1).
    pub fn task(&mut self, m: &ObservedMessage, state: TaskState) {
        self.stream.set_task(&m.native_id, state, None);
    }

    /// Seals the open unit where its close now holds as far as the account
    /// vouches, or its mode or scope changed (§FS-names.1.5, §FS-names.6), and
    /// titles a unit Akoe's own message opened, which the Record transaction
    /// leaves to the daemon (§AR-ledger.3, §FS-interfaces.3.4).
    pub fn check(&mut self, tx: &Tx<'_>) -> Result<(), StoreError> {
        if let Some(Sealed { unit, seal }) = self.stream.check(&self.reading, self.moment) {
            tx.seal_unit(self.unit_id(tx, unit)?, seal)?;
        }
        for u in tx.units_of(self.key)? {
            if u.title.is_none() && u.members > 0 {
                self.title(tx, u.ordinal)?;
            }
        }
        Ok(())
    }

    fn unit_id(&self, tx: &Tx<'_>, n: UnitOrdinal) -> Result<UnitId, StoreError> {
        tx.units_of(self.key)?
            .into_iter()
            .find(|u| u.ordinal == n)
            .map(|u| u.id)
            .ok_or(StoreError::Conflict(
                "the cutter names a unit the stream lacks",
            ))
    }

    /// `<counterpart or room name>: <first line>` of the unit's opening
    /// message (§FS-interfaces.3.4).
    fn title(&self, tx: &Tx<'_>, n: UnitOrdinal) -> Result<(), StoreError> {
        let unit = self.unit_id(tx, n)?;
        let members = tx.members(unit)?;
        let Some(first) = members.first() else {
            return Ok(());
        };
        let counterpart = |m: &akoe_store::MemberRecord| {
            m.author_name
                .clone()
                .unwrap_or_else(|| m.author.to_string())
        };
        let prefix = match &self.name {
            Some(name) => name.clone(),
            None => match members
                .iter()
                .chain(&tx.messages_of(self.key)?)
                .find(|m| !m.mine)
            {
                Some(other) => counterpart(other),
                None => self.id.to_string(),
            },
        };
        let words = match &first.tombstone {
            Some(t) => title::deleted(t.deletion_text.as_deref()),
            None => title::line(first.words.as_deref(), &first.attachments),
        };
        tx.set_title(unit, Some(&title::unit(&prefix, &words)))
    }
}
