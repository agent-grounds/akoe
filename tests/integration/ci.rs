//! The workflows run what §AR-testing.9 says they run: every pull request the
//! layers that need only the fakes, and every night and before a release the
//! layers that need more, each with the switch that makes it run rather than
//! skip (§AR-testing.9.2).
//!
//! The workflows are read as text, top-level keys and jobs by their indent,
//! which is all the shape the checks need.

use std::path::Path;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// The loop test that needs both the loop's and the network layer's switch,
/// by the path a test-name filter reads.
const GREENMAIL_LOOP: &str =
    "loop_greenmail::a_supplier_thread_on_greenmail_goes_round_the_loop_until_settle_archives_it";

fn read(path: &str) -> String {
    let full = Path::new(ROOT).join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

/// The lines under the top-level `key:`, up to the next top-level key.
fn section<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let header = format!("{key}:");
    let mut lines = text.lines().skip_while(|l| l.trim_end() != header);
    assert!(lines.next().is_some(), "no top-level `{header}`");
    lines
        .take_while(|l| l.is_empty() || l.starts_with(' ') || l.starts_with('#'))
        .collect()
}

/// Each job under `jobs:`, by name, with its lines.
fn jobs(text: &str) -> Vec<(String, Vec<&str>)> {
    let mut found: Vec<(String, Vec<&str>)> = Vec::new();
    for line in section(text, "jobs") {
        let indent = line.len() - line.trim_start().len();
        if indent == 2 && line.trim_end().ends_with(':') {
            found.push((line.trim().trim_end_matches(':').to_owned(), Vec::new()));
        } else if let Some((_, body)) = found.last_mut() {
            body.push(line);
        }
    }
    found
}

fn job<'a>(jobs: &'a [(String, Vec<&'a str>)], name: &str) -> &'a [&'a str] {
    jobs.iter()
        .find(|(n, _)| n == name)
        .map(|(_, body)| body.as_slice())
        .unwrap_or_else(|| panic!("nightly.yml has no `{name}` job"))
}

fn sets(body: &[&str], key: &str, value: &str) -> bool {
    body.iter()
        .any(|l| l.trim() == format!("{key}: {value}") || l.trim() == format!("{key}: \"{value}\""))
}

#[test]
fn the_layers_a_pull_request_skips_run_nightly_and_before_a_release() {
    // §AR-testing.9.2: the network layer, the ephor loop and the install test, never on a push.
    let nightly = read(".github/workflows/nightly.yml");
    let on = section(&nightly, "on").join("\n");
    for trigger in [
        "schedule:",
        "- cron:",
        "workflow_dispatch:",
        "workflow_call:",
    ] {
        assert!(
            on.contains(trigger),
            "nightly.yml is not run on `{trigger}`"
        );
    }
    for trigger in ["push:", "pull_request:"] {
        assert!(!on.contains(trigger), "nightly.yml runs on `{trigger}`");
    }

    let jobs = jobs(&nightly);
    let looped = job(&jobs, "loop");
    // §AR-testing.6.1: a job that runs the loop sets both, so a loop that cannot run fails.
    assert!(
        sets(looped, "AKOE_EPHOR_REQUIRED", "1"),
        "the loop may skip"
    );
    let src = looped
        .iter()
        .find_map(|l| l.trim().strip_prefix("AKOE_EPHOR_SRC: "))
        .expect("the loop job names no ephor clone");
    // Outside the checkout, so the repository scan (§FS-privacy.3) never reads ephor.
    assert!(
        src.starts_with("${{ runner.temp }}"),
        "ephor is cloned at {src}"
    );
    let pin = read("tests/ephor.pin");
    assert!(
        looped.iter().any(|l| l.contains("tests/ephor.pin")) && !nightly.contains(pin.trim()),
        "the loop job must fetch the commit tests/ephor.pin names, never a copy of it"
    );
    // §AR-testing.9.2: the loop on GreenMail needs both layers, so the loop job runs the container.
    assert!(
        sets(looped, "AKOE_NETWORK_TESTS", "1"),
        "the loop on GreenMail may skip"
    );
    assert!(
        looped.iter().any(|l| l.contains("podman --version")),
        "the loop job does not ask for podman"
    );
    let filter = looped
        .iter()
        .find_map(|l| l.split_once("cargo test")?.1.split_once(" -- "))
        .map(|(_, f)| f.trim());
    assert!(
        filter.is_none_or(|f| GREENMAIL_LOOP.contains(f)),
        "the loop job's filter {filter:?} leaves out {GREENMAIL_LOOP}"
    );
    assert!(sets(job(&jobs, "network"), "AKOE_NETWORK_TESTS", "1"));
    assert!(sets(job(&jobs, "install"), "AKOE_INSTALL_TESTS", "1"));

    for (name, body) in &jobs {
        let tests: Vec<&&str> = body.iter().filter(|l| l.contains("cargo test")).collect();
        assert!(!tests.is_empty(), "the `{name}` job runs no tests");
        for line in tests {
            // `--test` would build none of the binaries the harness starts (§AR-testing.4).
            assert!(
                line.contains("cargo test --workspace --locked") && !line.contains(" --test "),
                "the `{name}` job runs `{}`",
                line.trim()
            );
        }
    }
}

/// The value of `key:` in `text`, as `GRUND_VERSION: 0.23.0` gives `0.23.0`.
fn value<'a>(text: &'a str, key: &str) -> &'a str {
    text.lines()
        .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix(": "))
        .unwrap_or_else(|| panic!("no `{key}:`"))
}

/// Every version `doc` names right after `tool `, as `grund 0.19.0`.
fn versions<'a>(doc: &'a str, tool: &str) -> Vec<&'a str> {
    let lead = format!("{tool} ");
    doc.match_indices(&lead)
        .map(|(at, _)| &doc[at + lead.len()..])
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .map(|rest| {
            rest.split(|c: char| !(c.is_ascii_digit() || c == '.'))
                .next()
                .unwrap()
        })
        .map(|v| v.trim_end_matches('.'))
        .collect()
}

#[test]
fn the_docs_name_the_gates_ci_runs_at_the_versions_it_pins() {
    // §AR-testing.9.3: a gate or a pin that moves takes README.md and AGENTS.md with it.
    let ci = read(".github/workflows/ci.yml");
    let gates: Vec<&str> = ci
        .lines()
        .filter_map(|l| l.trim().strip_prefix("run: "))
        .filter(|run| !run.starts_with("rustup") && !run.starts_with('|'))
        .collect();
    assert!(gates.len() >= 6, "ci.yml runs {gates:?}");
    for doc in ["README.md", "AGENTS.md"] {
        let text = read(doc);
        for gate in &gates {
            assert!(text.contains(gate), "{doc} does not name the gate `{gate}`");
        }
        for (tool, key) in [("grund", "GRUND_VERSION"), ("fissile", "FISSILE_VERSION")] {
            let pinned = value(&ci, key);
            let named = versions(&text, tool);
            assert!(
                named.contains(&pinned),
                "{doc} does not name {tool} {pinned}"
            );
            assert!(
                named.iter().all(|v| *v == pinned),
                "{doc} names {tool} {named:?}; ci.yml pins {pinned}"
            );
        }
    }
}
