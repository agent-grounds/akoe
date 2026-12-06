//! The keys Akoe keeps and the network's own ids it carries (§AR-store.2).
//!
//! Internal keys never change and never leave Akoe except inside a reply
//! descriptor (§AR-forge.4): a conversation's integer key, an operation's
//! number, an account's UUID and its identity epoch. Network ids are carried as
//! the network gave them, and never reach a log (§FS-privacy.2.3).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::ParseError;

macro_rules! int_key {
    ($(#[$doc:meta])* $ty:ident($int:ty), $what:literal) => {
        $(#[$doc])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $ty(pub $int);

        impl $ty {
            /// The integer itself.
            pub fn get(self) -> $int {
                self.0
            }
        }

        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl FromStr for $ty {
            type Err = ParseError;
            fn from_str(s: &str) -> Result<Self, ParseError> {
                if (s.len() > 1 && s.starts_with('0')) || s.starts_with('+') {
                    return Err(ParseError::new($what, s, "not in canonical decimal"));
                }
                s.parse::<$int>()
                    .map(Self)
                    .map_err(|e| ParseError::new($what, s, e))
            }
        }
    };
}

int_key!(
    /// A conversation's internal key, the `conversation` row's integer, which
    /// never changes: a native thread's or a whole stream's, never a unit's
    /// (§AR-store.2, §AR-store.2.1).
    ConversationKey(u64),
    "conversation key"
);
int_key!(
    /// An operation's number, per account and increasing (§AR-ledger.1).
    OperationNumber(u64),
    "operation number"
);
int_key!(
    /// A gap's number in the account's record, which `akoe ack-gap` names
    /// (§FS-record.3.4).
    GapId(u64),
    "gap id"
);

/// An account's identity epoch, from 1; an identity reset moves it, and with it
/// every reported id, and leaves every internal key as it was (§FS-names.4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct IdentityEpoch(u32);

impl IdentityEpoch {
    /// The epoch every account starts in.
    pub const FIRST: Self = Self(1);

    /// The epoch `n`, which must be at least 1.
    pub fn new(n: u32) -> Option<Self> {
        (n >= 1).then_some(Self(n))
    }

    /// The epoch as a number.
    pub fn get(self) -> u32 {
        self.0
    }

    /// The epoch an identity reset moves this one to.
    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

impl TryFrom<u32> for IdentityEpoch {
    type Error = ParseError;
    fn try_from(n: u32) -> Result<Self, ParseError> {
        Self::new(n).ok_or_else(|| ParseError::new("identity epoch", n.to_string(), "below 1"))
    }
}

impl From<IdentityEpoch> for u32 {
    fn from(e: IdentityEpoch) -> u32 {
        e.0
    }
}

impl fmt::Display for IdentityEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// An account's internal UUID: it stays inside Akoe, pairing again to the same
/// verified identity keeps it, and pairing another identity makes a new one
/// (§FS-names.4.1). A reply descriptor carries it (§AR-forge.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AccountUuid(pub uuid::Uuid);

impl AccountUuid {
    /// A fresh random UUID, for an account's first pairing or a new identity.
    pub fn new_random() -> Self {
        Self(uuid::Uuid::new_v4())
    }
}

impl fmt::Display for AccountUuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.as_hyphenated())
    }
}

impl FromStr for AccountUuid {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let u = uuid::Uuid::parse_str(s).map_err(|e| ParseError::new("account UUID", s, e))?;
        if u.as_hyphenated().to_string() != s {
            return Err(ParseError::new(
                "account UUID",
                s,
                "not lower-case hyphenated",
            ));
        }
        Ok(Self(u))
    }
}

crate::serde_via_str!(AccountUuid);

macro_rules! text_id {
    ($(#[$doc:meta])* $ty:ident, $what:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $ty(String);

        impl $ty {
            /// The id as the network or the caller gave it.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl FromStr for $ty {
            type Err = ParseError;
            fn from_str(s: &str) -> Result<Self, ParseError> {
                check_text($what, s)?;
                Ok(Self(s.to_owned()))
            }
        }

        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl AsRef<str> for $ty {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        crate::serde_via_str!($ty);
    };
}

/// Checks that `s` is non-empty and holds no control character or whitespace.
pub(crate) fn check_text(what: &'static str, s: &str) -> Result<(), ParseError> {
    if s.is_empty() {
        return Err(ParseError::new(what, s, "empty"));
    }
    if let Some(c) = s.chars().find(|c| c.is_control() || c.is_whitespace()) {
        return Err(ParseError::new(what, s, format!("holds {c:?}")));
    }
    Ok(())
}

text_id!(
    /// A message's or conversation's native id: a `Message-ID` (with its angle
    /// brackets), a JID, a LID, a Slack `ts`, a Matrix event id, or the digest
    /// Akoe gives a mail with no `Message-ID` (§AR-networks.4, §AR-store.2).
    NativeId,
    "native id"
);
text_id!(
    /// A stream's id, the network's id for the venue, such as
    /// `15550142@s.whatsapp.net`; its units are reported as `<stream>~<n>`
    /// (§FS-names.1.1).
    StreamId,
    "stream id"
);
text_id!(
    /// A person's native id in the network's author form, such as
    /// `orders@supplier.example.org`, `+15550142`, `8411337102341@lid` or
    /// `T024BE7LD/U012AB3CD` (§FS-names.4.4). An adapter reports these; the
    /// actor decides which are the owner's (§AR-networks.2, §FS-names.4.2).
    PersonId,
    "person id"
);
text_id!(
    /// The caller's key of an `akoe send`, unique within the account, such as
    /// `lead-12-outreach-1` (§FS-sending.7).
    CallerKey,
    "caller key"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_keys_round_trip_in_canonical_decimal() {
        assert_eq!(
            "17".parse::<ConversationKey>().unwrap(),
            ConversationKey(17)
        );
        assert_eq!(OperationNumber(41).to_string(), "41");
        for bad in ["017", "+1", "-1", "", "1.0"] {
            assert!(bad.parse::<OperationNumber>().is_err(), "{bad:?}");
        }
        assert_eq!(serde_json::to_string(&OperationNumber(7)).unwrap(), "7");
    }

    #[test]
    fn epochs_start_at_one() {
        assert_eq!(IdentityEpoch::FIRST.get(), 1);
        assert_eq!(IdentityEpoch::FIRST.next().get(), 2);
        assert!(IdentityEpoch::new(0).is_none());
        assert!(serde_json::from_str::<IdentityEpoch>("0").is_err());
        assert_eq!(serde_json::from_str::<IdentityEpoch>("2").unwrap().get(), 2);
    }

    #[test]
    fn account_uuids_are_lower_case_hyphenated() {
        let s = "0b6e6c1a-2f4e-4c8b-9a51-3d2f1e0c9b7a";
        assert_eq!(s.parse::<AccountUuid>().unwrap().to_string(), s);
        assert!(s.to_uppercase().parse::<AccountUuid>().is_err());
        assert!(s.replace('-', "").parse::<AccountUuid>().is_err());
    }

    #[test]
    fn text_ids_refuse_whitespace_and_emptiness() {
        let id: NativeId = "<a1@supplier.example.org>".parse().unwrap();
        assert_eq!(id.as_str(), "<a1@supplier.example.org>");
        assert_eq!(
            "+15550142".parse::<PersonId>().unwrap().to_string(),
            "+15550142"
        );
        assert!("".parse::<CallerKey>().is_err());
        assert!("lead 12".parse::<CallerKey>().is_err());
        assert!("lead-12-outreach-1".parse::<CallerKey>().is_ok());
    }
}
