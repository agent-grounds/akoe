//! Every test command the repository gives builds the binaries the tests
//! start: a `--workspace` run, narrowed after `--` and never by `--test`; and
//! the cost measurement's is the release run §AR-testing.7 names
//! (§AR-testing.9.6).
//!
//! A command is read from the words cargo test to the end of its code span
//! or its line: anywhere in `README.md`, `AGENTS.md`, the Markdown under
//! `docs/` and the workflows, and where a backtick opens it in a `.rs` file
//! under `tests/` or `crates/`, so code that only matches on the words is not
//! read as one.

use std::fs;
use std::path::{Path, PathBuf};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

const COMMAND: &str = "cargo test";

/// Every file under `dir` whose extension is `ext`, past any `target/`.
fn walk(dir: &Path, ext: &str, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if !path.ends_with("target") {
                walk(&path, ext, found);
            }
        } else if path.extension().is_some_and(|e| e == ext) {
            found.push(path);
        }
    }
}

/// The commands `text` gives; in Rust source only those a backtick opens.
fn commands(text: &str, rust: bool) -> Vec<&str> {
    text.match_indices(COMMAND)
        .filter(|(at, _)| !rust || text[..*at].ends_with('`'))
        .map(|(at, _)| {
            let rest = &text[at..];
            rest[..rest.find(['`', '\n']).unwrap_or(rest.len())].trim_end()
        })
        .collect()
}

/// Cargo's own arguments: those before the `--` that hands the rest to the
/// tests.
fn cargo_args(command: &str) -> Vec<&str> {
    command
        .split_whitespace()
        .take_while(|a| *a != "--")
        .collect()
}

/// A `--workspace` run with no `--test` among cargo's own arguments.
fn workspace_run(command: &str) -> bool {
    let args = cargo_args(command);
    args.contains(&"--workspace")
        && !args
            .iter()
            .any(|a| *a == "--test" || a.starts_with("--test="))
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_command_is_read_to_the_end_of_its_span_or_line() {
    // §AR-testing.9.6: in a code span, on a workflow's line, and never from code.
    let doc = "run cargo test --workspace -- loop_` here\n  run: cargo test -p x --test e2e\n";
    assert_eq!(
        commands(doc, false),
        [
            "cargo test --workspace -- loop_",
            "cargo test -p x --test e2e"
        ]
    );
    assert!(commands("l.contains(\"cargo test\")", true).is_empty());
    assert!(workspace_run(
        "cargo test --workspace --locked -- --test-threads 1"
    ));
    assert!(!workspace_run("cargo test --workspace --test e2e -- cost"));
    assert!(!workspace_run("cargo test --test=e2e --workspace"));
    assert!(!workspace_run("cargo test -p akoe-daemon"));
}

#[test]
fn every_test_command_the_repository_gives_is_a_workspace_run() {
    // §AR-testing.9.6: `--test` builds none of the binaries the tests start.
    let root = Path::new(ROOT);
    let mut prose = vec![root.join("README.md"), root.join("AGENTS.md")];
    walk(&root.join("docs"), "md", &mut prose);
    walk(&root.join(".github/workflows"), "yml", &mut prose);
    let mut source = Vec::new();
    walk(&root.join("tests"), "rs", &mut source);
    walk(&root.join("crates"), "rs", &mut source);

    let mut wrong = Vec::new();
    let mut read_any = false;
    for (files, rust) in [(prose, false), (source, true)] {
        for file in files {
            let text = read(&file);
            for command in commands(&text, rust) {
                read_any = true;
                if !workspace_run(command) {
                    let file = file.strip_prefix(root).unwrap().display();
                    wrong.push(format!("{file}: `{command}`"));
                }
            }
        }
    }
    assert!(read_any, "the repository gives no test command");
    assert!(
        wrong.is_empty(),
        "these test commands build none of the binaries the tests start:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_cost_measurement_is_run_in_a_release_build() {
    // §AR-testing.7: the person who measures runs the command it names, in a release build.
    let root = Path::new(ROOT);
    let spec = read(&root.join("docs/architecture/AR-testing.md"));
    let measurements: String = spec
        .lines()
        .skip_while(|l| !l.starts_with("## 7. "))
        .take_while(|l| !l.starts_with("## 8. "))
        .collect::<Vec<_>>()
        .join("\n");
    let named = commands(&measurements, false);
    let cost = read(&root.join("tests/e2e/mail/cost.rs"));
    let given = commands(&cost, true);
    assert_eq!(named.len(), 1, "AR-testing.7 names {named:?}");
    assert_eq!(
        given, named,
        "cost.rs gives another command than AR-testing.7"
    );
    let (cargo, tests) = named[0].split_once(" -- ").unwrap_or((named[0], ""));
    assert!(
        workspace_run(named[0])
            && cargo_args(cargo).contains(&"--release")
            && tests.split_whitespace().any(|a| a == "--ignored"),
        "AR-testing.7 names `{}`",
        named[0]
    );
}
