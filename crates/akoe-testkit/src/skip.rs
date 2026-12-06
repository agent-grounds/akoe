//! A test that returns without playing what it cites says so where a person
//! reads it, beside its `ok` (§AR-testing.9.2.2).
//!
//! The test harness captures what `print!` and `eprint!` write from a test
//! and shows it only for a test that fails, so a skip said with `eprintln!`
//! is thrown away behind the test's `ok`. [`say`] writes to the process's
//! stderr itself, which the harness does not capture. [`rerun`] runs one test
//! of the calling test binary in a child, as a plain `cargo test --workspace`
//! runs it, so a test can read what that run shows.

use std::fmt::Display;
use std::io::Write;
use std::process::Command;

/// Writes `line`, which starts `skipped`, to the process's stderr past the
/// harness's capture, in one write so that parallel tests do not interleave
/// it.
pub fn say(line: impl Display) {
    let line = format!("{line}\n");
    // Nothing is left to tell when stderr itself is gone.
    let _ = std::io::stderr().lock().write_all(line.as_bytes());
}

/// Runs `test`, a test of the calling test binary named by its full path,
/// alone in a child with `unset` and the harness's own `RUST_TEST_NOCAPTURE`
/// removed from its environment; asserts that it passed, and returns the
/// stderr a person running it would see beside its `ok`.
pub fn rerun(test: &str, unset: &[&str]) -> String {
    let exe = std::env::current_exe().expect("the test binary has a path");
    let mut child = Command::new(exe);
    child
        .args(["--exact", test])
        .env_remove("RUST_TEST_NOCAPTURE");
    for var in unset {
        child.env_remove(var);
    }
    let out = child.output().expect("the test binary runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success() && stdout.contains(&format!("test {test} ... ok")),
        "{test} did not pass alone:\n{stdout}\n{stderr}"
    );
    stderr
}
