//! The docs name only test files that exist: every `.rs` path under a
//! `tests/` directory that `README.md`, `AGENTS.md` or a Markdown file under
//! `docs/` names is a file of the repository (§AR-testing.9.5).

use std::fs;
use std::path::{Path, PathBuf};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// `README.md`, `AGENTS.md` and every Markdown file under `docs/`.
fn docs() -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "md") {
                found.push(path);
            }
        }
    }
    let root = Path::new(ROOT);
    let mut found = vec![root.join("README.md"), root.join("AGENTS.md")];
    walk(&root.join("docs"), &mut found);
    found.sort();
    found
}

/// Every path in `text` that ends in `.rs` and has a `tests` directory in it.
fn test_paths(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || "_-./".contains(c)))
        .map(|t| t.trim_end_matches('.'))
        .filter(|t| t.ends_with(".rs"))
        .filter(|t| t.starts_with("tests/") || t.contains("/tests/"))
        .collect()
}

#[test]
fn a_test_path_is_found_however_the_docs_write_it() {
    // §AR-testing.9.5: in backticks, in a sentence, in a link, from a crate.
    let text = "`tests/e2e/kill.rs`'s `scene`; see tests/e2e/mail/cost.rs. \
                [it](../../crates/akoe-config/tests/quota.rs) and tests/e2e/, \
                not src/lib.rs";
    assert_eq!(
        test_paths(text),
        [
            "tests/e2e/kill.rs",
            "tests/e2e/mail/cost.rs",
            "../../crates/akoe-config/tests/quota.rs",
        ]
    );
}

#[test]
fn every_test_file_the_docs_name_exists() {
    // §AR-testing.9.5: a test moved or renamed takes the docs with it.
    let root = Path::new(ROOT);
    let mut missing = Vec::new();
    for doc in docs() {
        let text = fs::read_to_string(&doc).unwrap();
        for path in test_paths(&text) {
            // A relative link is read from the doc's directory, a bare path from the root.
            let base = if path.starts_with('.') {
                doc.parent().unwrap()
            } else {
                root
            };
            if !base.join(path).is_file() {
                let doc = doc.strip_prefix(root).unwrap().display();
                missing.push(format!("{doc}: {path}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "the docs name test files that do not exist:\n{}",
        missing.join("\n")
    );
}
