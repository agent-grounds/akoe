//! An account's record quota and the warning level beside it (§FS-record.4.3,
//! §AR-store.5).
//!
//! A quota is written as bytes, `2147483648`, or with a binary unit,
//! `"2 GiB"`; its warning level the same way or as a share of the quota,
//! `"90%"`. A full quota fails the source and refuses new operations; a quota
//! past its warning level is listed in `akoe:attention` (§FS-interfaces.8).

use crate::tree::{Doc, Item};

/// The binary units a size may carry.
const UNITS: [(&str, u64); 5] = [
    ("B", 1),
    ("KiB", 1 << 10),
    ("MiB", 1 << 20),
    ("GiB", 1 << 30),
    ("TiB", 1 << 40),
];

/// A declared quota, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    /// The quota.
    pub bytes: u64,
    /// The warning level, below the quota, if the account declares one.
    pub warning: Option<u64>,
}

/// Where a record's size stands against its quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaLevel {
    /// Below the warning level, or with none declared.
    Under,
    /// Past the warning level: listed in `akoe:attention`.
    Warning,
    /// Reached: the source fails and new operations are refused.
    Full,
}

impl Quota {
    /// Where a record of `used` bytes stands (§FS-record.4.3).
    pub fn level(&self, used: u64) -> QuotaLevel {
        if used >= self.bytes {
            QuotaLevel::Full
        } else if self.warning.is_some_and(|w| used > w) {
            QuotaLevel::Warning
        } else {
            QuotaLevel::Under
        }
    }

    /// Whether a commit that leaves the record at `after` bytes may be made;
    /// the one that would pass the quota is not (§AR-store.5).
    pub fn admits(&self, after: u64) -> bool {
        after <= self.bytes
    }
}

/// A size in bytes, or `None` with the problem recorded.
pub(crate) fn size(doc: &mut Doc<'_>, item: &Item<'_, '_>) -> Option<u64> {
    if !item.is_str() {
        return item.uint(doc, 1);
    }
    let s = item.str(doc)?;
    let parsed = parse_size(s);
    if parsed.is_none() {
        item.fail(
            doc,
            "expected a number of bytes, or a whole number with B, KiB, MiB, GiB or TiB",
        );
    }
    parsed
}

fn parse_size(s: &str) -> Option<u64> {
    let s = s.trim();
    let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (n, unit) = s.split_at(digits);
    let n: u64 = n.parse().ok()?;
    let unit = unit.trim_start();
    let (_, mult) = UNITS.iter().find(|(u, _)| *u == unit)?;
    n.checked_mul(*mult).filter(|b| *b > 0)
}

/// A warning level against `quota`, as a size or a percentage of it.
pub(crate) fn warning(doc: &mut Doc<'_>, item: &Item<'_, '_>, quota: u64) -> Option<u64> {
    let bytes = match item.is_str().then(|| item.str(doc)).flatten() {
        Some(s) if s.trim_end().ends_with('%') => {
            let pct: Option<u64> = s.trim_end().trim_end_matches('%').trim().parse().ok();
            let Some(pct) = pct.filter(|p| (1..100).contains(p)) else {
                item.fail(doc, "a percentage of the quota is between 1% and 99%");
                return None;
            };
            u64::try_from(u128::from(quota) * u128::from(pct) / 100).ok()?
        }
        _ => size(doc, item)?,
    };
    if bytes >= quota {
        item.fail(doc, "the warning level must be below the quota");
        return None;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_gib_is_the_quota_of_the_example() {
        // §FS-record.4.3.1: wa-me declares 2 GiB, full at 2147483648 bytes exactly.
        assert_eq!(parse_size("2 GiB"), Some(2_147_483_648));
        assert_eq!(parse_size("2GiB"), Some(2_147_483_648));
        assert_eq!(parse_size("512 MiB"), Some(512 << 20));
        assert_eq!(parse_size("10 B"), Some(10));
        for bad in ["", "2", "2 gb", "2.5 GiB", "0 GiB", "GiB", "-1 GiB"] {
            assert_eq!(parse_size(bad), None, "{bad:?}");
        }
        let q = Quota {
            bytes: 2_147_483_648,
            warning: Some(1_932_735_283),
        };
        assert_eq!(q.level(2_147_483_648), QuotaLevel::Full);
        assert_eq!(q.level(2_000_000_000), QuotaLevel::Warning);
        assert_eq!(q.level(1_932_735_283), QuotaLevel::Under);
        assert!(q.admits(2_147_483_648));
        assert!(!q.admits(2_147_483_649));
        let bare = Quota {
            bytes: 100,
            warning: None,
        };
        assert_eq!(bare.level(99), QuotaLevel::Under);
        assert_eq!(bare.level(100), QuotaLevel::Full);
    }
}
