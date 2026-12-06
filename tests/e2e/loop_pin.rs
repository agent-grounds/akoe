//! The ephor the loop tests drive: built at the commit `tests/ephor.pin`
//! names, the ephor §FS-loop is played against, or the loop is skipped saying
//! why.
//!
//! The `ephor` on `PATH` is never used, since nothing says which commit it
//! was built from. `AKOE_EPHOR_SRC` names a clone of ephor holding the pinned
//! commit. Its tree at that commit is exported with `git archive` into a cache
//! keyed by the commit (`AKOE_EPHOR_CACHE`, or `ephor-pin/` beside the tests'
//! target directory) and built there with `cargo build --locked`, into
//! `AKOE_EPHOR_TARGET` where it is set. With no clone named, or a build that
//! fails, each loop test returns having played nothing and says so on stderr;
//! `AKOE_EPHOR_REQUIRED=1`, which the job that runs the loop sets, makes that
//! a failure instead, so a skipped loop is never read as a passed one.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Names a clone of ephor holding the pinned commit.
pub const SRC_ENV: &str = "AKOE_EPHOR_SRC";
/// Names the cache the pinned tree and its build go to.
pub const CACHE_ENV: &str = "AKOE_EPHOR_CACHE";
/// Names the target directory of the ephor build, where not the cache's.
pub const TARGET_ENV: &str = "AKOE_EPHOR_TARGET";
/// Set to `1`, a loop that cannot run fails rather than skips.
pub const REQUIRED_ENV: &str = "AKOE_EPHOR_REQUIRED";

const PIN_FILE: &str = include_str!("../ephor.pin");
const PROVENANCE: &str = include_str!("../ephor/PROVENANCE");

/// The pinned commit.
pub fn pin() -> &'static str {
    PIN_FILE.trim()
}

/// The pinned ephor, built once per test process; none after saying on
/// stderr why `test` is skipped.
pub fn ephor(test: &str) -> Option<PathBuf> {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    match BUILT.get_or_init(build) {
        Ok(path) => Some(path.clone()),
        Err(why) if required() => panic!("{REQUIRED_ENV} is set and the loop cannot run: {why}"),
        Err(why) => {
            eprintln!("skipped {test}: the ephor loop did not run: {why}");
            None
        }
    }
}

fn required() -> bool {
    std::env::var(REQUIRED_ENV).is_ok_and(|v| v == "1")
}

fn build() -> Result<PathBuf, String> {
    let src = std::env::var_os(SRC_ENV)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            format!(
                "{SRC_ENV} names no ephor clone; set it to a clone of agent-grounds/ephor holding \
                 {} to play the loop",
                pin()
            )
        })?;
    let cache = match std::env::var_os(CACHE_ENV).filter(|s| !s.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => target_dir()?.join("ephor-pin"),
    };
    let dir = cache.join(pin());
    let tree = export(&src, &dir)?;
    let target = std::env::var_os(TARGET_ENV)
        .filter(|s| !s.is_empty())
        .map_or_else(|| dir.join("target"), PathBuf::from);
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--locked", "--bin", "ephor"])
        .current_dir(&tree)
        .env("CARGO_TARGET_DIR", &target)
        .env_remove("CARGO_BUILD_TARGET_DIR")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cargo could not run: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.lines().rev().take(12).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        return Err(format!(
            "building ephor at {} failed:\n{}",
            pin(),
            tail.join("\n")
        ));
    }
    let bin = target.join("debug").join("ephor");
    if bin.is_file() {
        Ok(bin)
    } else {
        Err(format!("the build left no {}", bin.display()))
    }
}

/// The pinned tree under `dir`, exported once; a half-written export is
/// never taken for a whole one, since it is renamed into place at the end.
fn export(src: &Path, dir: &Path) -> Result<PathBuf, String> {
    let tree = dir.join("src");
    let stamp = tree.join(".akoe-pin");
    if std::fs::read_to_string(&stamp).is_ok_and(|s| s.trim() == pin()) {
        return Ok(tree);
    }
    let commit = format!("{}^{{commit}}", pin());
    let has = git(src)
        .args(["cat-file", "-e", &commit])
        .status()
        .map_err(|e| format!("git could not run: {e}"))?;
    if !has.success() {
        return Err(format!(
            "{} holds no commit {}; fetch it there",
            src.display(),
            pin()
        ));
    }
    let partial = dir.join(format!("src.partial-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&partial);
    std::fs::create_dir_all(&partial).map_err(|e| format!("{}: {e}", partial.display()))?;
    let mut archive = git(src)
        .args(["archive", "--format=tar", pin()])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git archive could not run: {e}"))?;
    let tar = Command::new("tar")
        .arg("-x")
        .arg("-C")
        .arg(&partial)
        .stdin(archive.stdout.take().ok_or("git archive gave no output")?)
        .status()
        .map_err(|e| format!("tar could not run: {e}"))?;
    let archived = archive.wait().map_err(|e| e.to_string())?;
    if !(tar.success() && archived.success()) {
        return Err(format!("exporting {} from {} failed", pin(), src.display()));
    }
    std::fs::write(partial.join(".akoe-pin"), pin()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&tree);
    if std::fs::rename(&partial, &tree).is_err() {
        // Another process exported it first.
        let _ = std::fs::remove_dir_all(&partial);
    }
    Ok(tree)
}

/// `git -C <dir>` with none of git's repository variables, so a hook's
/// `GIT_DIR` never points it at the repository being committed to.
fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    cmd
}

/// The tests' target directory: the test runs from `<target>/<profile>/deps`.
fn target_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.ancestors()
        .nth(3)
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("{} has no target directory", exe.display()))
}

#[test]
fn the_pin_names_the_commit_the_vendored_schemas_came_from() {
    // §FS-loop: the loop plays against the ephor Akoe pins, and the schemas are that commit's.
    assert_eq!(pin(), akoe_testkit::ephor::EPHOR_PIN);
    assert!(
        PROVENANCE.contains(pin()),
        "tests/ephor/PROVENANCE names another commit"
    );
}
