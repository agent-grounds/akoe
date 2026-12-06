//! A fake account's directory, as a test steers it from outside `akoed`:
//! commands appended, records read back (§AR-testing.4.1).
//!
//! The directory lives at `<home>/fake/<account>/`, where `akoed` built with
//! `fake-network` looks for it at start; its existence is what puts the
//! account on the fake network. The fake applies each command once, before
//! every call it serves, and appends a record of each submission, read,
//! settle and visible act, so a test counts submissions from outside.

use std::io;
use std::path::{Path, PathBuf};

use akoe_net_fake::control::{self, Command, Record};

/// One fake account's directory.
#[derive(Debug, Clone)]
pub struct FakeAccount {
    dir: PathBuf,
}

impl FakeAccount {
    pub(super) fn create(dir: PathBuf) -> io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    /// The directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Appends `command`, which the fake applies before its next call.
    pub fn send(&self, command: &Command) -> io::Result<()> {
        control::send(&self.dir, command)
    }

    /// Every record the fake appended so far, in order.
    pub fn records(&self) -> io::Result<Vec<Record>> {
        control::records(&self.dir)
    }

    /// How many submissions reached the fake's network so far.
    pub fn submissions(&self) -> io::Result<usize> {
        Ok(self
            .records()?
            .iter()
            .filter(|r| matches!(r, Record::Submission { .. }))
            .count())
    }
}
