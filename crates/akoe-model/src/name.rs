//! The names a person gives in Akoe's configuration: accounts, sources, scopes
//! and projects (§FS-interfaces.1.2).
//!
//! A provider name is a permanent key of ephor's rows, `<provider>:<id>`, so it
//! can hold no `:`; an account name is a directory under
//! `~/.local/state/akoe/` (§FS-privacy.2.1), so it can hold no `/`. One grammar
//! serves all four: an ASCII letter or digit, then letters, digits, `.`, `_`
//! or `-`, at most 64 bytes. The specs name no grammar; this is the narrowest
//! that admits every name they use, such as `mail-me`, `wa-me-direct`, `all`
//! and `crop-warden`.

use std::fmt;
use std::str::FromStr;

use crate::error::ParseError;

/// The longest name, in bytes.
pub const NAME_MAX: usize = 64;

/// Checks `s` against the name grammar, for a value of kind `what`.
pub fn check_name(what: &'static str, s: &str) -> Result<(), ParseError> {
    let bytes = s.as_bytes();
    let Some(first) = bytes.first() else {
        return Err(ParseError::new(what, s, "empty"));
    };
    if s.len() > NAME_MAX {
        return Err(ParseError::new(
            what,
            s,
            format!("longer than {NAME_MAX} bytes"),
        ));
    }
    if !first.is_ascii_alphanumeric() {
        return Err(ParseError::new(
            what,
            s,
            "must start with a letter or digit",
        ));
    }
    if let Some(c) = s
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
    {
        return Err(ParseError::new(what, s, format!("holds {c:?}")));
    }
    Ok(())
}

macro_rules! name_type {
    ($(#[$doc:meta])* $ty:ident, $what:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $ty(String);

        impl $ty {
            /// The name as written.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl FromStr for $ty {
            type Err = ParseError;
            fn from_str(s: &str) -> Result<Self, ParseError> {
                check_name($what, s)?;
                Ok(Self(s.to_owned()))
            }
        }

        impl TryFrom<&str> for $ty {
            type Error = ParseError;
            fn try_from(s: &str) -> Result<Self, ParseError> {
                s.parse()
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

name_type!(
    /// An Akoe account, such as `mail-me`: the name a request routes by
    /// (§AR-overview.3) and every line Akoe writes for ephor starts with
    /// (§AR-forge.1).
    AccountName,
    "account name"
);
name_type!(
    /// A source's provider name, such as `wa-me-direct`: ephor's permanent key
    /// for the source's rows (§FS-interfaces.1.2).
    ProviderName,
    "provider name"
);
name_type!(
    /// A declared scope of an account, such as `all`, `direct` or `rooms`
    /// (§FS-interfaces.1.2).
    ScopeName,
    "scope name"
);
name_type!(
    /// A project named by `akoe send --as`, such as `crop-warden`: provenance,
    /// never authentication (§FS-sending.8).
    ProjectName,
    "project name"
);

impl ScopeName {
    /// `all`, the one scope of an account that is not split, unless its
    /// configuration names it otherwise (§FS-interfaces.1.2).
    pub fn all() -> Self {
        Self("all".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_the_specs_use_parses() {
        for s in [
            "mail-me",
            "wa-me-direct",
            "wa-me-rooms",
            "slack-ag-rooms",
            "discord-ag-rooms",
            "mail-sourcing",
            "mail-small",
            "mail-test",
        ] {
            assert_eq!(s.parse::<AccountName>().unwrap().to_string(), s);
            assert_eq!(s.parse::<ProviderName>().unwrap().as_str(), s);
        }
        for s in ["all", "direct", "rooms"] {
            assert_eq!(s.parse::<ScopeName>().unwrap().to_string(), s);
        }
        for s in ["crop-warden", "rhei", "ephor"] {
            assert_eq!(s.parse::<ProjectName>().unwrap().to_string(), s);
        }
        assert_eq!(ScopeName::all().as_str(), "all");
    }

    #[test]
    fn names_that_would_break_a_row_key_or_a_path_are_refused() {
        for s in ["", "wa:me", "mail/me", "..", "-x", ".x", "mail me", "mé"] {
            assert!(s.parse::<ProviderName>().is_err(), "{s:?}");
            assert!(s.parse::<AccountName>().is_err(), "{s:?}");
        }
        assert!("a".repeat(NAME_MAX + 1).parse::<AccountName>().is_err());
        assert!("a".repeat(NAME_MAX).parse::<AccountName>().is_ok());
    }

    #[test]
    fn names_travel_as_strings() {
        let a: AccountName = serde_json::from_str("\"mail-me\"").unwrap();
        assert_eq!(serde_json::to_string(&a).unwrap(), "\"mail-me\"");
        assert!(serde_json::from_str::<AccountName>("\"wa:me\"").is_err());
    }
}
