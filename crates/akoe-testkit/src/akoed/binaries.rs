//! Finding `akoed`, `akoe` and `akoe-forge`: next to the test executable,
//! where `cargo test --workspace` builds them, or in the directory
//! `AKOE_BIN_DIR` names (§AR-testing.4).
//!
//! `akoed` must carry both test features, `fake-network` and
//! `fault-injection`, which it names in `akoed --version`; one built without
//! them is refused with how to build it, rather than run as if it had them.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::HarnessError;

/// The environment variable naming another directory of the binaries.
pub const BIN_DIR_ENV: &str = "AKOE_BIN_DIR";

/// The features every test's `akoed` carries (§AR-testing.4, §AR-testing.5).
pub const TEST_FEATURES: [&str; 2] = ["fake-network", "fault-injection"];

/// The three binaries a test runs.
#[derive(Debug, Clone)]
pub struct Binaries {
    /// `akoed`.
    pub akoed: PathBuf,
    /// `akoe`.
    pub akoe: PathBuf,
    /// `akoe-forge`.
    pub forge: PathBuf,
}

impl Binaries {
    /// The binaries in `AKOE_BIN_DIR`, or next to the test executable: a test
    /// runs from `target/<profile>/deps/`, the binaries are in
    /// `target/<profile>/`.
    pub fn locate() -> Result<Self, HarnessError> {
        let dir = match std::env::var_os(BIN_DIR_ENV) {
            Some(d) if !d.is_empty() => PathBuf::from(d),
            _ => beside_test()?,
        };
        Self::in_dir(&dir)
    }

    /// The binaries in `dir`, `akoed` checked for the test features.
    pub fn in_dir(dir: &Path) -> Result<Self, HarnessError> {
        let bin = Self {
            akoed: dir.join("akoed"),
            akoe: dir.join("akoe"),
            forge: dir.join("akoe-forge"),
        };
        for exe in [&bin.akoed, &bin.akoe, &bin.forge] {
            if !exe.is_file() {
                return Err(HarnessError::Binary(format!(
                    "{} is not built; run `cargo test --workspace`, or build it and name its \
                     directory in {BIN_DIR_ENV}",
                    exe.display()
                )));
            }
        }
        let version = Command::new(&bin.akoed).arg("--version").output()?;
        let printed = String::from_utf8_lossy(&version.stdout);
        let missing: Vec<&str> = TEST_FEATURES
            .into_iter()
            .filter(|f| !printed.contains(f))
            .collect();
        if !missing.is_empty() {
            return Err(HarnessError::Binary(format!(
                "{} lacks {}; build it with `cargo build -p akoe-daemon --features \
                 fake-network,fault-injection`",
                bin.akoed.display(),
                missing.join(" and ")
            )));
        }
        Ok(bin)
    }
}

fn beside_test() -> Result<PathBuf, HarnessError> {
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| HarnessError::Binary("the test executable has no directory".into()))?;
    Ok(if dir.ends_with("deps") {
        dir.parent().unwrap_or(dir).to_owned()
    } else {
        dir.to_owned()
    })
}
