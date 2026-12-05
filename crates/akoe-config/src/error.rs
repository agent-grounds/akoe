//! What is wrong with a configuration, said so a person can find it: the file,
//! the line and column, and the key (§FS-interfaces.7, §FS-privacy.2.3).
//!
//! A problem never quotes a value. The files hold addresses, numbers and the
//! network's ids, and `akoed` logs a configuration it cannot load, so a problem
//! names only the file, where in it, the key's path and why; a key that is
//! itself a network's id, such as a room in an `attention` table, is shown as
//! `<room>` and found by its line.

use std::fmt;
use std::path::{Path, PathBuf};

/// Where a key sits in a file: `scope[0].selection`, `mail.imap.port`, or
/// `attention.<room>` for a key that is a network's id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyPath(String);

impl KeyPath {
    /// The file's root table.
    pub fn root() -> Self {
        Self::default()
    }

    /// The path of `key` under this one.
    pub fn key(&self, key: &str) -> Self {
        if self.0.is_empty() {
            Self(key.to_owned())
        } else {
            Self(format!("{}.{key}", self.0))
        }
    }

    /// The path of the `i`th item of the array at this one.
    pub fn index(&self, i: usize) -> Self {
        Self(format!("{}[{i}]", self.0))
    }

    /// The path of a key that is a network's id, shown only as `<what>`.
    pub fn masked(&self, what: &str) -> Self {
        self.key(&format!("<{what}>"))
    }

    /// Whether this is the root.
    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// The path as written in a problem.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for KeyPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One thing wrong with one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The file.
    pub file: PathBuf,
    /// The line and column, counted from 1, where the file has one to point at.
    pub at: Option<(u32, u32)>,
    /// The key, unless the problem is the file's as a whole.
    pub key: Option<KeyPath>,
    /// Why, in words that quote no value.
    pub why: String,
}

impl Problem {
    /// A problem with `file` as a whole, such as one that cannot be read.
    pub fn file(file: &Path, why: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            at: None,
            key: None,
            why: why.into(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file.display())?;
        if let Some((line, column)) = self.at {
            write!(f, ":{line}:{column}")?;
        }
        match &self.key {
            Some(k) if !k.is_root() => write!(f, ": {k}: {}", self.why),
            _ => write!(f, ": {}", self.why),
        }
    }
}

/// A configuration that cannot be loaded, with every problem found, in file
/// order: nothing of it applies until all are fixed (§FS-record.7).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct ConfigError {
    /// The problems, never empty.
    pub problems: Vec<Problem>,
}

impl ConfigError {
    /// Whether any problem is in `file` at `key`, as tests ask.
    pub fn names(&self, file: &str, key: &str) -> bool {
        self.problems.iter().any(|p| {
            p.file.file_name().is_some_and(|n| n == file)
                && p.key.as_ref().map_or("", KeyPath::as_str) == key
        })
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, p) in self.problems.iter().enumerate() {
            if i > 0 {
                f.write_str("\n")?;
            }
            write!(f, "{p}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_names_the_file_the_place_and_the_key() {
        let p = Problem {
            file: "/var/lib/akoe/.config/akoe/mail-me.toml".into(),
            at: Some((7, 13)),
            key: Some(KeyPath::root().key("scope").index(0).key("selection")),
            why: "expected one of filtered, all-delivered".into(),
        };
        assert_eq!(
            p.to_string(),
            "/var/lib/akoe/.config/akoe/mail-me.toml:7:13: scope[0].selection: expected one of \
             filtered, all-delivered"
        );
        let e = ConfigError { problems: vec![p] };
        assert!(e.names("mail-me.toml", "scope[0].selection"));
        assert!(!e.names("mail-me.toml", "scope[0]"));
    }

    #[test]
    fn a_key_that_is_a_network_id_is_masked() {
        // §FS-privacy.2.3: a group's id is a network id, never written to a log.
        let k = KeyPath::root().key("attention").masked("room");
        assert_eq!(k.to_string(), "attention.<room>");
        let p = Problem::file(Path::new("akoe.toml"), "cannot read: not found");
        assert_eq!(p.to_string(), "akoe.toml: cannot read: not found");
    }
}
