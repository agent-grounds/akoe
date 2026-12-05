//! How the model's values are written to and read from SQLite columns
//! (§AR-store.2): times as nanoseconds since the Unix epoch, so they order and
//! keep the network's full precision (§AR-forge.2), closed words as text, ids
//! in their one canonical spelling (§AR-store.1), and lists as JSON.

use std::fmt::Display;
use std::str::FromStr;

use akoe_model::Timestamp;
use akoe_model::message::TaskState;
use akoe_model::operation::{Finding, OperationKind, OperationState};
use akoe_model::scope::AttentionMode;
use akoe_model::unit::{SealReason, UnitKind};
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// A time column: nanoseconds since the Unix epoch, which orders as the time
/// does and keeps every digit the network gave.
pub(crate) struct T(pub Timestamp);

impl ToSql for T {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        let n = i64::try_from(self.0.unix_nanos())
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        Ok(ToSqlOutput::from(n))
    }
}

impl FromSql for T {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        let n = i64::column_result(v)?;
        Timestamp::from_unix_nanos(i128::from(n))
            .map(T)
            .ok_or(FromSqlError::OutOfRange(n))
    }
}

/// An optional time, as a bindable value.
pub(crate) fn ot(t: Option<Timestamp>) -> Option<T> {
    t.map(T)
}

/// A value spelled by its canonical string: an id, a room, a name, a date.
pub(crate) struct S<V>(pub V);

impl<V: Display> ToSql for S<V> {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.0.to_string()))
    }
}

impl<V: FromStr> FromSql for S<V>
where
    V::Err: std::error::Error + Send + Sync + 'static,
{
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        let s = v.as_str()?;
        s.parse()
            .map(S)
            .map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// A value kept as JSON: a list of addresses or ids, attachments, a payload.
pub(crate) struct J<V>(pub V);

impl<V: Serialize> ToSql for J<V> {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        let s = serde_json::to_string(&self.0)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        Ok(ToSqlOutput::from(s))
    }
}

impl<V: DeserializeOwned> FromSql for J<V> {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        let s = v.as_str()?;
        serde_json::from_str(s)
            .map(J)
            .map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// A closed word of the model, as the column's `CHECK` constraint spells it.
pub(crate) trait Word: Sized + Copy + 'static {
    /// Every value, with its word.
    const ALL: &'static [(Self, &'static str)];
}

/// A closed word as a column value.
pub(crate) struct W<V>(pub V);

impl<V: Word + PartialEq> ToSql for W<V> {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        let word = V::ALL
            .iter()
            .find(|(v, _)| *v == self.0)
            .map(|(_, w)| *w)
            .unwrap_or_default();
        Ok(ToSqlOutput::from(word))
    }
}

impl<V: Word> FromSql for W<V> {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        let s = v.as_str()?;
        V::ALL
            .iter()
            .find(|(_, w)| *w == s)
            .map(|(v, _)| W(*v))
            .ok_or(FromSqlError::InvalidType)
    }
}

macro_rules! words {
    ($ty:ty: $($v:expr => $w:literal),+ $(,)?) => {
        impl Word for $ty {
            const ALL: &'static [(Self, &'static str)] = &[$(($v, $w)),+];
        }
    };
}

words!(OperationKind: OperationKind::Reply => "reply", OperationKind::Send => "send");
words!(OperationState:
    OperationState::Admitted => "admitted",
    OperationState::Attempting => "attempting",
    OperationState::Accepted => "accepted",
    OperationState::Rejected => "rejected",
    OperationState::Unknown => "unknown",
);
words!(Finding: Finding::Sent => "sent", Finding::NotSent => "not-sent");
words!(UnitKind:
    UnitKind::Thread => "thread",
    UnitKind::Episode => "episode",
    UnitKind::Exchange => "exchange",
);
words!(SealReason:
    SealReason::Closed => "closed",
    SealReason::Mode => "mode",
    SealReason::Scope => "scope",
);
words!(AttentionMode:
    AttentionMode::All => "all",
    AttentionMode::Addressed => "addressed",
    AttentionMode::None => "none",
);
words!(TaskState: TaskState::Open => "open", TaskState::Resolved => "resolved");

/// A `u64` key as SQLite's signed integer; keys Akoe issues stay far below
/// `i64::MAX`.
pub(crate) fn i(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// A SQLite integer as a `u64` key; a negative value never occurs.
pub(crate) fn u(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

/// A SQLite integer as a `u32`, such as a uid or a UID.
pub(crate) fn u32_of(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn times_keep_full_precision_and_order() {
        // §AR-store.2: the sent time at the network's full precision.
        let c = Connection::open_in_memory().unwrap();
        let t: Timestamp = "2026-12-01T08:00:00.123456789Z".parse().unwrap();
        let back: T = c.query_row("SELECT ?1", [T(t)], |r| r.get(0)).unwrap();
        assert_eq!(back.0, t);
        let later: Timestamp = "2026-12-01T08:00:01Z".parse().unwrap();
        let ordered: bool = c
            .query_row("SELECT ?1 < ?2", [T(t), T(later)], |r| r.get(0))
            .unwrap();
        assert!(ordered);
    }

    #[test]
    fn words_round_trip_and_refuse_strangers() {
        let c = Connection::open_in_memory().unwrap();
        let back: W<Finding> = c
            .query_row("SELECT ?1", [W(Finding::NotSent)], |r| r.get(0))
            .unwrap();
        assert_eq!(back.0, Finding::NotSent);
        let bad = c.query_row("SELECT 'maybe'", [], |r| r.get::<_, W<Finding>>(0));
        assert!(bad.is_err());
    }
}
