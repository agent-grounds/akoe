//! Where Akoe's files live under its own user's home (§FS-privacy.2.1).
//!
//! `~` is the home of Akoe's own user, `/var/lib/akoe`, never the owner's
//! (§FS-privacy.2.2): the configuration is under `~/.config/akoe`, an account's
//! sessions and credentials under `~/.secrets/akoe/<account>/`, and its record
//! under `~/.local/state/akoe/<account>/`. The home is injectable, so a test
//! runs a whole daemon in a temporary directory.

use std::path::{Path, PathBuf};

use akoe_model::AccountName;

/// The configuration's main file, which lists the accounts in the order the
/// printer prints their sources (§AR-forge.5); an account cannot share its
/// name.
pub const MAIN_FILE: &str = "akoe.toml";

/// The account name [`MAIN_FILE`] takes.
pub const RESERVED_ACCOUNT: &str = "akoe";

/// The directories of one Akoe installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    home: PathBuf,
}

impl Layout {
    /// Akoe's own user's home (§FS-privacy.2.1).
    pub const HOME: &'static str = "/var/lib/akoe";

    /// The environment variable that names another home, for tests and for a
    /// packaging that puts the user elsewhere.
    pub const HOME_ENV: &'static str = "AKOE_HOME";

    /// The layout under `home`.
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into() }
    }

    /// The layout under `$AKOE_HOME`, else under [`Layout::HOME`]; never the
    /// caller's `$HOME`, which would be the owner's (§FS-privacy.2.2).
    pub fn from_env() -> Self {
        match std::env::var_os(Self::HOME_ENV) {
            Some(h) if !h.is_empty() => Self::new(h),
            _ => Self::new(Self::HOME),
        }
    }

    /// The home.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// `~/.config/akoe`, edited with `sudoedit -u akoe` (§FS-interfaces.7).
    pub fn config_dir(&self) -> PathBuf {
        self.home.join(".config").join("akoe")
    }

    /// `~/.config/akoe/akoe.toml`.
    pub fn main_file(&self) -> PathBuf {
        self.config_dir().join(MAIN_FILE)
    }

    /// `~/.config/akoe/<account>.toml`, as `mail-sourcing.toml` holds
    /// `senders` and `replies` (§FS-sending.8).
    pub fn account_file(&self, account: &AccountName) -> PathBuf {
        self.config_dir().join(format!("{account}.toml"))
    }

    /// `~/.secrets/akoe/<account>/`: the account's session and credentials,
    /// guarded as a password is (§FS-privacy.2.1).
    pub fn secrets_dir(&self, account: &AccountName) -> PathBuf {
        self.home
            .join(".secrets")
            .join("akoe")
            .join(account.as_str())
    }

    /// `~/.local/state/akoe/<account>/`: the account's record (§FS-record.2).
    pub fn record_dir(&self, account: &AccountName) -> PathBuf {
        self.home
            .join(".local")
            .join("state")
            .join("akoe")
            .join(account.as_str())
    }
}

impl Default for Layout {
    fn default() -> Self {
        Self::new(Self::HOME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_places_of_an_account() {
        // §FS-privacy.2.1's table, and its example: signal-me's session under ~/.secrets.
        let l = Layout::default();
        let a: AccountName = "signal-me".parse().unwrap();
        assert_eq!(l.config_dir(), Path::new("/var/lib/akoe/.config/akoe"));
        assert_eq!(
            l.main_file(),
            Path::new("/var/lib/akoe/.config/akoe/akoe.toml")
        );
        assert_eq!(
            l.secrets_dir(&a),
            Path::new("/var/lib/akoe/.secrets/akoe/signal-me")
        );
        assert_eq!(
            l.record_dir(&a),
            Path::new("/var/lib/akoe/.local/state/akoe/signal-me")
        );
        let m: AccountName = "mail-sourcing".parse().unwrap();
        assert_eq!(
            l.account_file(&m),
            Path::new("/var/lib/akoe/.config/akoe/mail-sourcing.toml")
        );
    }

    #[test]
    fn the_home_is_injectable() {
        let l = Layout::new("/tmp/akoe-test");
        assert_eq!(l.home(), Path::new("/tmp/akoe-test"));
        assert_eq!(l.config_dir(), Path::new("/tmp/akoe-test/.config/akoe"));
    }
}
