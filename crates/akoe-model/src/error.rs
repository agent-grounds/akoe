//! The one error every parser in the model returns (§AR-crates.1).
//!
//! A string that does not parse, or parses but is not in its canonical form,
//! is refused with the kind of thing it was meant to be and why, so the
//! canonical spelling of ids and rooms holds at every boundary
//! (§FS-names.3.1, §FS-names.1.3).

use std::fmt;

/// A string that is not a valid, canonical value of some model type.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a valid {what}: {input:?}: {why}")]
pub struct ParseError {
    /// The kind of value being parsed, such as `account name` or `room`.
    pub what: &'static str,
    /// The input, as given.
    pub input: String,
    /// Why it was refused.
    pub why: String,
}

impl ParseError {
    /// A refusal of `input` as a `what`, for the reason `why`.
    pub fn new(what: &'static str, input: impl Into<String>, why: impl fmt::Display) -> Self {
        Self {
            what,
            input: input.into(),
            why: why.to_string(),
        }
    }
}

/// Implements `Serialize` and `Deserialize` through `Display` and `FromStr`.
///
/// The value travels as its canonical string, and deserializing refuses what
/// `FromStr` refuses.
#[macro_export]
macro_rules! serde_via_str {
    ($ty:ty) => {
        impl ::serde::Serialize for $ty {
            fn serialize<S: ::serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
        impl<'de> ::serde::Deserialize<'de> for $ty {
            fn deserialize<D: ::serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = <::std::borrow::Cow<'de, str> as ::serde::Deserialize>::deserialize(d)?;
                s.parse().map_err(::serde::de::Error::custom)
            }
        }
    };
}
