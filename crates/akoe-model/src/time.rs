//! Time as Akoe reports it: at the network's full precision, never rounded
//! (§AR-networks.2, §FS-interfaces.3.1).
//!
//! A [`Timestamp`] is a UTC instant with nanoseconds, printed in RFC 3339 with
//! as many fractional digits as it needs, so Slack's microseconds and
//! Matrix's milliseconds survive. A [`CalendarDate`] is a scope's start date
//! (§FS-record.7) or a backup copy's date; an [`Interval`] is a gap
//! (§FS-record.3.4).

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime, UtcOffset};

use crate::error::ParseError;

/// An instant, in UTC, at nanosecond precision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(OffsetDateTime);

impl Timestamp {
    /// The instant `t`, normalized to UTC.
    pub fn new(t: OffsetDateTime) -> Self {
        Self(t.to_offset(UtcOffset::UTC))
    }

    /// The instant `nanos` nanoseconds after the Unix epoch.
    pub fn from_unix_nanos(nanos: i128) -> Option<Self> {
        OffsetDateTime::from_unix_timestamp_nanos(nanos)
            .ok()
            .map(Self)
    }

    /// Nanoseconds since the Unix epoch.
    pub fn unix_nanos(self) -> i128 {
        self.0.unix_timestamp_nanos()
    }

    /// The instant as a `time` value, in UTC.
    pub fn get(self) -> OffsetDateTime {
        self.0
    }

    /// The instant `d` later.
    pub fn plus(self, d: Duration) -> Self {
        Self(self.0 + d)
    }

    /// The instant `d` later, or none past the last instant a time holds.
    pub fn checked_plus(self, d: Duration) -> Option<Self> {
        self.0.checked_add(d.try_into().ok()?).map(Self)
    }

    /// The calendar date of the instant, in UTC.
    pub fn date(self) -> CalendarDate {
        CalendarDate(self.0.date())
    }

    /// The form a diagnosis prints an interval's ends in: to the minute where
    /// seconds and fractions are zero, as in `2026-12-01T08:00Z`, and in full
    /// otherwise, as in `2026-12-01T08:00:07Z` (§FS-record.3.4.1).
    pub fn compact(self) -> String {
        let t = self.0;
        if t.second() == 0 && t.nanosecond() == 0 {
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}Z",
                t.year(),
                u8::from(t.month()),
                t.day(),
                t.hour(),
                t.minute()
            )
        } else {
            self.to_string()
        }
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.0.format(&Rfc3339).map_err(|_| fmt::Error)?;
        f.write_str(&s)
    }
}

impl FromStr for Timestamp {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        OffsetDateTime::parse(s, &Rfc3339)
            .map(Self::new)
            .map_err(|e| ParseError::new("timestamp", s, e))
    }
}

crate::serde_via_str!(Timestamp);

/// The finest step a network's times carry (§AR-forge.2): two messages of one
/// author at one instant are told apart by the smallest step it allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimePrecision {
    /// Whole seconds, as a mail `Date` header.
    Seconds,
    /// Milliseconds, as Matrix.
    Millis,
    /// Microseconds, as Slack's `ts`.
    Micros,
    /// Nanoseconds.
    Nanos,
}

impl TimePrecision {
    /// The smallest step the precision allows.
    pub fn step(self) -> Duration {
        match self {
            TimePrecision::Seconds => Duration::from_secs(1),
            TimePrecision::Millis => Duration::from_millis(1),
            TimePrecision::Micros => Duration::from_micros(1),
            TimePrecision::Nanos => Duration::from_nanos(1),
        }
    }
}

/// A calendar date, printed `YYYY-MM-DD`: a scope's start date, which never
/// moves (§FS-record.7), or the date of a backup copy (§FS-record.2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalendarDate(pub Date);

impl CalendarDate {
    /// The date `days` before this one, as the filtered mail scope's start date
    /// is filled in 30 days before the activation (§FS-record.7.2).
    pub fn days_before(self, days: u16) -> Option<Self> {
        self.0
            .checked_sub(time::Duration::days(i64::from(days)))
            .map(Self)
    }
}

impl fmt::Display for CalendarDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = self.0;
        write!(
            f,
            "{:04}-{:02}-{:02}",
            d.year(),
            u8::from(d.month()),
            d.day()
        )
    }
}

impl FromStr for CalendarDate {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let fmt = time::macros::format_description!("[year]-[month]-[day]");
        Date::parse(s, &fmt)
            .map(Self)
            .map_err(|e| ParseError::new("date", s, e))
    }
}

crate::serde_via_str!(CalendarDate);

/// An interval of time, such as a gap Akoe cannot recover (§FS-record.3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Interval {
    /// Where it starts.
    pub from: Timestamp,
    /// Where it ends.
    pub to: Timestamp,
}

impl fmt::Display for Interval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "between {} and {}",
            self.from.compact(),
            self.to.compact()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_precision_survives_a_round_trip() {
        for s in [
            "2026-10-07T09:14:00Z",
            "2026-10-07T09:14:00.5Z",
            "2026-10-07T09:14:00.123Z",
            "2026-10-07T09:14:00.123456Z",
            "2026-10-07T09:14:00.123456789Z",
        ] {
            let t: Timestamp = s.parse().unwrap();
            assert_eq!(t.to_string(), s);
        }
    }

    #[test]
    fn offsets_normalize_to_utc() {
        let t: Timestamp = "2026-10-07T11:14:00+02:00".parse().unwrap();
        assert_eq!(t.to_string(), "2026-10-07T09:14:00Z");
    }

    #[test]
    fn the_smallest_step_tells_ties_apart() {
        let t: Timestamp = "2026-10-07T09:14:00.123456Z".parse().unwrap();
        let later = t.plus(TimePrecision::Micros.step());
        assert_eq!(later.to_string(), "2026-10-07T09:14:00.123457Z");
        assert!(later > t);
    }

    #[test]
    fn a_time_past_the_last_one_held_is_none() {
        let t: Timestamp = "2026-10-07T09:14:00Z".parse().unwrap();
        let week = Duration::from_secs(7 * 86_400);
        assert_eq!(t.checked_plus(week), Some(t.plus(week)));
        assert_eq!(
            t.checked_plus(Duration::from_secs(3_000_000 * 86_400)),
            None
        );
        assert_eq!(t.checked_plus(Duration::MAX), None);
    }

    #[test]
    fn a_gap_prints_as_the_spec_writes_it() {
        // §FS-record.3.4's example diagnosis.
        let gap = Interval {
            from: "2026-03-01T08:00:00Z".parse().unwrap(),
            to: "2026-03-03T09:00:00Z".parse().unwrap(),
        };
        assert_eq!(
            gap.to_string(),
            "between 2026-03-01T08:00Z and 2026-03-03T09:00Z"
        );
    }

    #[test]
    fn an_end_with_seconds_prints_in_full_rfc_3339() {
        // §FS-record.3.4.1: to the minute only when the seconds are zero, a fraction included.
        let t: Timestamp = "2026-12-01T08:00:07Z".parse().unwrap();
        assert_eq!(t.compact(), "2026-12-01T08:00:07Z");
        let t: Timestamp = "2026-12-01T08:00:00.5Z".parse().unwrap();
        assert_eq!(t.compact(), "2026-12-01T08:00:00.5Z");
        let gap = Interval {
            from: "2026-12-01T08:00:07Z".parse().unwrap(),
            to: "2026-12-01T11:00:00Z".parse().unwrap(),
        };
        assert_eq!(
            gap.to_string(),
            "between 2026-12-01T08:00:07Z and 2026-12-01T11:00Z"
        );
    }

    #[test]
    fn the_filtered_start_date_is_thirty_days_back() {
        // §FS-record.7.2's example: an activation on 2026-12-05 offers 2026-11-05.
        let d: CalendarDate = "2026-12-05".parse().unwrap();
        assert_eq!(d.days_before(30).unwrap().to_string(), "2026-11-05");
        assert!("2026-1-5".parse::<CalendarDate>().is_err());
    }
}
