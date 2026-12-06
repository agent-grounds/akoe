//! The `alias` and `person_alias` tables (§AR-store.2).
//!
//! An alias is a native form of a conversation: a `Message-ID`, an id that
//! `References` names, a JID's LID or phone form. A newly revealed form joins
//! the conversation and changes no id (§FS-names.1.3). A person alias maps a
//! native form of a person to the form first reported for them, which their
//! messages keep (§FS-names.4.4).

use akoe_model::{ConversationKey, NativeId, PersonId, Timestamp};
use rusqlite::{OptionalExtension, params};

use crate::codec::{S, T, i, u};
use crate::error::Result;
use crate::store::Tx;

/// What adding an alias found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AliasOutcome {
    /// The form is new, and now names the conversation.
    Added,
    /// The form already names this conversation or one of its merge set.
    Known,
    /// The form names another conversation: the two are one thread, which
    /// the caller records as a merge (§FS-names.1.4).
    Other(ConversationKey),
}

impl Tx<'_> {
    /// Adds `native` as a form of `key`, unless it names a conversation
    /// already (§FS-names.1.3).
    pub fn add_alias(
        &self,
        native: &NativeId,
        key: ConversationKey,
        at: Timestamp,
    ) -> Result<AliasOutcome> {
        let held: Option<i64> = self
            .conn()
            .query_row(
                "SELECT conversation FROM alias WHERE native = ?1",
                [S(native)],
                |r| r.get(0),
            )
            .optional()?;
        match held.map(|k| ConversationKey(u(k))) {
            None => {
                self.conn().execute(
                    "INSERT INTO alias (native, conversation, added_at) VALUES (?1, ?2, ?3)",
                    params![S(native), i(key.0), T(at)],
                )?;
                Ok(AliasOutcome::Added)
            }
            Some(other) if self.canonical(other)? == self.canonical(key)? => {
                Ok(AliasOutcome::Known)
            }
            Some(other) => Ok(AliasOutcome::Other(other)),
        }
    }

    /// The forms recorded for `key` itself.
    pub fn aliases(&self, key: ConversationKey) -> Result<Vec<NativeId>> {
        let mut st = self
            .conn()
            .prepare_cached("SELECT native FROM alias WHERE conversation = ?1 ORDER BY native")?;
        let ids = st
            .query_map([i(key.0)], |r| Ok(r.get::<_, S<NativeId>>(0)?.0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }

    /// The conversation the record holds `native` under, retired ones
    /// included: by its alias, else by an observed message with that id
    /// (§AR-networks.4 step 4).
    pub fn conversation_of(&self, native: &NativeId) -> Result<Option<ConversationKey>> {
        let alias: Option<i64> = self
            .conn()
            .query_row(
                "SELECT conversation FROM alias WHERE native = ?1",
                [S(native)],
                |r| r.get(0),
            )
            .optional()?;
        let key = match alias {
            Some(k) => Some(k),
            None => self.conn().query_row(
                "SELECT MIN(conversation) FROM observed WHERE native_id = ?1",
                [S(native)],
                |r| r.get(0),
            )?,
        };
        Ok(key.map(|k| ConversationKey(u(k))))
    }

    /// Records that `alias` is another form of the person known as `person`,
    /// and returns the form first reported for them, which their messages
    /// keep (§FS-names.4.4).
    pub fn add_person_alias(
        &self,
        person: &PersonId,
        alias: &PersonId,
        at: Timestamp,
    ) -> Result<PersonId> {
        let first = self.person_form(person)?.unwrap_or_else(|| person.clone());
        for form in [person, alias] {
            self.conn().execute(
                "INSERT OR IGNORE INTO person_alias (native, person, added_at)
                 VALUES (?1, ?2, ?3)",
                params![S(form), S(&first), T(at)],
            )?;
        }
        Ok(first)
    }

    /// The form first reported for the person `native` names, if the record
    /// holds an alias for it.
    pub fn person_form(&self, native: &PersonId) -> Result<Option<PersonId>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT person FROM person_alias WHERE native = ?1",
                [S(native)],
                |r| r.get::<_, S<PersonId>>(0),
            )
            .optional()?
            .map(|s| s.0))
    }

    /// Every other form of the person whose first form is `person`, which
    /// `akoe thread` lists and a native mention is matched through
    /// (§FS-names.4.2, §FS-names.4.4).
    pub fn person_aliases(&self, person: &PersonId) -> Result<Vec<PersonId>> {
        let mut st = self.conn().prepare_cached(
            "SELECT native FROM person_alias WHERE person = ?1 AND native != ?1 ORDER BY native",
        )?;
        let forms = st
            .query_map([S(person)], |r| Ok(r.get::<_, S<PersonId>>(0)?.0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(forms)
    }
}
