//! What a source reports a conversation as, and ephor's key for its row
//! (§FS-names.1).
//!
//! A reported id is a native thread's id (an issued id such as `k1` on generic
//! mail), or a unit of a stream, `<stream id>~<n>` (§FS-names.1.1). ephor keys
//! the row `<provider>:<id>` (§FS-names, §AR-rpc.2.2). A string ending in `~`
//! and a canonical positive decimal is a unit key; any other is a thread's or
//! a stream's id, which only `akoed` can tell apart (§AR-rpc.2.1).

use std::fmt;
use std::str::FromStr;

use crate::error::ParseError;
use crate::ids::{StreamId, check_text};
use crate::issued::IssuedId;
use crate::name::ProviderName;

/// A unit's ordinal in its stream, from 1, issued once and never reused
/// (§FS-names.1.5, §AR-store.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitOrdinal(u32);

impl UnitOrdinal {
    /// The ordinal of a stream's first unit.
    pub const FIRST: Self = Self(1);

    /// The ordinal `n`, which must be at least 1.
    pub fn new(n: u32) -> Option<Self> {
        (n >= 1).then_some(Self(n))
    }

    /// The ordinal as a number.
    pub fn get(self) -> u32 {
        self.0
    }

    /// The ordinal the next unit of the stream takes.
    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

impl fmt::Display for UnitOrdinal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl serde::Serialize for UnitOrdinal {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u32(self.0)
    }
}

impl<'de> serde::Deserialize<'de> for UnitOrdinal {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let n = u32::deserialize(d)?;
        Self::new(n).ok_or_else(|| serde::de::Error::custom("a unit ordinal starts at 1"))
    }
}

/// A unit of a stream, `<stream id>~<n>`: an episode or an exchange
/// (§FS-names.1.5, §FS-names.1.6).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitKey {
    stream: StreamId,
    ordinal: UnitOrdinal,
}

impl UnitKey {
    /// Unit `ordinal` of `stream`.
    pub fn new(stream: StreamId, ordinal: UnitOrdinal) -> Self {
        Self { stream, ordinal }
    }

    /// The stream's id.
    pub fn stream(&self) -> &StreamId {
        &self.stream
    }

    /// The unit's ordinal.
    pub fn ordinal(&self) -> UnitOrdinal {
        self.ordinal
    }

    /// The short form a diagnosis names the unit by, such as `~3`
    /// (§FS-sending.5.3).
    pub fn short(&self) -> String {
        format!("~{}", self.ordinal)
    }
}

impl fmt::Display for UnitKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}~{}", self.stream, self.ordinal)
    }
}

impl FromStr for UnitKey {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let err = |why: &str| ParseError::new("unit key", s, why);
        let (stream, n) = s.rsplit_once('~').ok_or_else(|| err("no ~"))?;
        if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) || n.starts_with('0') {
            return Err(err("the ordinal is not a canonical positive decimal"));
        }
        let ordinal = n
            .parse::<u32>()
            .ok()
            .and_then(UnitOrdinal::new)
            .ok_or_else(|| err("the ordinal is out of range"))?;
        let stream = stream.parse().map_err(|e: ParseError| err(&e.why))?;
        Ok(Self { stream, ordinal })
    }
}

crate::serde_via_str!(UnitKey);

/// A conversation's reported id: a native thread's, a unit's, or, where a
/// request may name one, a stream's (§FS-names.1, §AR-rpc.2.1).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConversationId(String);

impl ConversationId {
    /// The id as reported.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The unit key it spells, if it is one.
    pub fn as_unit(&self) -> Option<UnitKey> {
        self.0.parse().ok()
    }

    /// The issued mail id it spells, if it is one.
    pub fn as_issued(&self) -> Option<IssuedId> {
        self.0.parse().ok()
    }
}

impl FromStr for ConversationId {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        check_text("conversation id", s)?;
        Ok(Self(s.to_owned()))
    }
}

impl fmt::Display for ConversationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<IssuedId> for ConversationId {
    fn from(id: IssuedId) -> Self {
        Self(id.to_string())
    }
}

impl From<UnitKey> for ConversationId {
    fn from(key: UnitKey) -> Self {
        Self(key.to_string())
    }
}

impl From<StreamId> for ConversationId {
    fn from(id: StreamId) -> Self {
        Self(id.as_str().to_owned())
    }
}

crate::serde_via_str!(ConversationId);

/// ephor's key for a row, `<provider>:<id>`, as one argument (§FS-interfaces.7,
/// §AR-rpc.2.2). It splits at the first `:`, since a provider name holds none.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RowKey {
    /// The source's provider name.
    pub provider: ProviderName,
    /// The conversation's reported id.
    pub id: ConversationId,
}

impl fmt::Display for RowKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.provider, self.id)
    }
}

impl FromStr for RowKey {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let (p, id) = s
            .split_once(':')
            .ok_or_else(|| ParseError::new("row key", s, "no :"))?;
        let provider = p
            .parse()
            .map_err(|e: ParseError| ParseError::new("row key", s, e.why))?;
        let id = id
            .parse()
            .map_err(|e: ParseError| ParseError::new("row key", s, e.why))?;
        Ok(Self { provider, id })
    }
}

crate::serde_via_str!(RowKey);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_keys_of_the_specs_examples() {
        // §FS-names.1.1: Ana's chat is reported as ~1, ~2, …
        let k: UnitKey = "15550142@s.whatsapp.net~3".parse().unwrap();
        assert_eq!(k.stream().as_str(), "15550142@s.whatsapp.net");
        assert_eq!(k.ordinal().get(), 3);
        assert_eq!(k.short(), "~3");
        assert_eq!(k.to_string(), "15550142@s.whatsapp.net~3");
        let next = UnitKey::new(k.stream().clone(), k.ordinal().next());
        assert_eq!(next.to_string(), "15550142@s.whatsapp.net~4");
        for s in ["D0456WXYZ~3", "G@g.us~1", "!room:example.org~12"] {
            assert_eq!(s.parse::<UnitKey>().unwrap().to_string(), s);
        }
    }

    #[test]
    fn non_canonical_unit_keys_are_refused() {
        for bad in ["~1", "x~0", "x~01", "x~", "x", "x~1a", "x~+1", "a b~1"] {
            assert!(bad.parse::<UnitKey>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_reported_id_says_what_it_spells() {
        let k1: ConversationId = "k1".parse().unwrap();
        assert_eq!(k1.as_issued().unwrap().key().get(), 1);
        assert!(k1.as_unit().is_none());
        let unit: ConversationId = "15550142@s.whatsapp.net~4".parse().unwrap();
        assert_eq!(unit.as_unit().unwrap().ordinal().get(), 4);
        let stream: ConversationId = "15550142@s.whatsapp.net".parse().unwrap();
        assert!(stream.as_unit().is_none() && stream.as_issued().is_none());
    }

    #[test]
    fn row_keys_split_at_the_first_colon() {
        // §AR-rpc.2.2's example, and a Matrix id that holds colons of its own.
        let r: RowKey = "wa-me-direct:15550142@s.whatsapp.net~3".parse().unwrap();
        assert_eq!(r.provider.as_str(), "wa-me-direct");
        assert_eq!(r.id.as_unit().unwrap().short(), "~3");
        let m: RowKey = "matrix-me:!room:example.org/$ev~2".parse().unwrap();
        assert_eq!(m.id.as_str(), "!room:example.org/$ev~2");
        assert_eq!(m.to_string(), "matrix-me:!room:example.org/$ev~2");
        assert_eq!(
            "mail-me:k1".parse::<RowKey>().unwrap().to_string(),
            "mail-me:k1"
        );
        assert!("mail-me".parse::<RowKey>().is_err());
        assert!(":k1".parse::<RowKey>().is_err());
    }
}
