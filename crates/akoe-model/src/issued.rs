//! The ids Akoe issues for generic mail threads, such as `k1` and `k17b`
//! (§FS-names.1.2).
//!
//! An issued id is derived from the conversation's internal key and the
//! account's identity epoch, so an identity reset changes every reported id by
//! moving the epoch and leaves every key, alias and operation as it was
//! (§AR-store.2): conversation 17 is `k17` in epoch 1 and `k17b` in epoch 2.
//! The epoch is written in bijective base 26 with epoch 1 unwritten: `b` is 2,
//! `z` is 26, `aa` is 27, as a spreadsheet names its columns (§FS-names.4.3.1).

use std::fmt;
use std::str::FromStr;

use crate::error::ParseError;
use crate::ids::{ConversationKey, IdentityEpoch};

/// An issued conversation id: `k`, the internal key in decimal, and the epoch
/// suffix (§FS-names.1.2, §FS-names.1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IssuedId {
    key: ConversationKey,
    epoch: IdentityEpoch,
}

impl IssuedId {
    /// The id conversation `key` is reported under in `epoch`.
    pub fn new(key: ConversationKey, epoch: IdentityEpoch) -> Self {
        Self { key, epoch }
    }

    /// The internal key it names.
    pub fn key(self) -> ConversationKey {
        self.key
    }

    /// The identity epoch it was issued in.
    pub fn epoch(self) -> IdentityEpoch {
        self.epoch
    }
}

/// Writes `n` in bijective base 26 over `a`..`z` (1 is `a`).
fn letters(mut n: u32) -> String {
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii letters")
}

/// Reads bijective base 26 over `a`..`z`; `None` on overflow.
fn from_letters(s: &str) -> Option<u32> {
    s.bytes().try_fold(0u32, |n, b| {
        n.checked_mul(26)?.checked_add(u32::from(b - b'a') + 1)
    })
}

impl fmt::Display for IssuedId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "k{}", self.key)?;
        if self.epoch != IdentityEpoch::FIRST {
            f.write_str(&letters(self.epoch.get()))?;
        }
        Ok(())
    }
}

impl FromStr for IssuedId {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let err = |why: &str| ParseError::new("issued id", s, why);
        let rest = s
            .strip_prefix('k')
            .ok_or_else(|| err("does not start with k"))?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (num, suffix) = rest.split_at(digits);
        if num.is_empty() {
            return Err(err("no key"));
        }
        let key: ConversationKey = num
            .parse()
            .map_err(|_| err("key not in canonical decimal"))?;
        let epoch = if suffix.is_empty() {
            IdentityEpoch::FIRST
        } else {
            if !suffix.bytes().all(|b| b.is_ascii_lowercase()) {
                return Err(err("epoch suffix is not lower-case letters"));
            }
            let n = from_letters(suffix).ok_or_else(|| err("epoch out of range"))?;
            if n < 2 {
                return Err(err("epoch 1 is written with no suffix"));
            }
            IdentityEpoch::new(n).expect("n >= 2")
        };
        Ok(Self { key, epoch })
    }
}

crate::serde_via_str!(IssuedId);

#[cfg(test)]
mod tests {
    use super::*;

    fn epoch(n: u32) -> IdentityEpoch {
        IdentityEpoch::new(n).unwrap()
    }

    #[test]
    fn the_specs_examples() {
        // §FS-names.1.2: the first issued id; §AR-store.2: k17, then k17b after a reset.
        assert_eq!(
            IssuedId::new(ConversationKey(1), IdentityEpoch::FIRST).to_string(),
            "k1"
        );
        assert_eq!(
            IssuedId::new(ConversationKey(17), epoch(1)).to_string(),
            "k17"
        );
        assert_eq!(
            IssuedId::new(ConversationKey(17), epoch(2)).to_string(),
            "k17b"
        );
        let k17b: IssuedId = "k17b".parse().unwrap();
        assert_eq!((k17b.key(), k17b.epoch()), (ConversationKey(17), epoch(2)));
    }

    #[test]
    fn epochs_round_trip_past_z() {
        // §AR-store.2.2: an issued id's epoch letters, worked out at every answer.
        for (n, s) in [
            (2, "k9b"),
            (26, "k9z"),
            (27, "k9aa"),
            (28, "k9ab"),
            (703, "k9aaa"),
        ] {
            let id = IssuedId::new(ConversationKey(9), epoch(n));
            assert_eq!(id.to_string(), s);
            assert_eq!(s.parse::<IssuedId>().unwrap(), id);
        }
        for n in 1..2000 {
            let id = IssuedId::new(ConversationKey(3), epoch(n));
            assert_eq!(id.to_string().parse::<IssuedId>().unwrap(), id);
        }
    }

    #[test]
    fn non_canonical_spellings_are_refused() {
        for bad in [
            "k",
            "K1",
            "k01",
            "k1a",
            "k1B",
            "1",
            "kb",
            "k1-b",
            "k1zzzzzzzzzz",
        ] {
            assert!(bad.parse::<IssuedId>().is_err(), "{bad:?}");
        }
    }
}
