//! What Akoe offers a caller is its three programs and nothing else: no crate
//! of the workspace is publishable, the only binaries are `akoed`, `akoe` and
//! `akoe-forge`, and nothing serves MCP (§FS-interfaces.6).
//!
//! The manifests are read as cargo reads them, with `cargo metadata
//! --no-deps`, so a crate added later is held to the same rule.

use std::collections::BTreeSet;
use std::process::Command;

use serde_json::Value;

/// The only programs Akoe builds.
const PROGRAMS: [&str; 3] = ["akoed", "akoe", "akoe-forge"];

/// Every package of the workspace, as `cargo metadata` describes it.
fn packages() -> Vec<Value> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let out = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: Value = serde_json::from_slice(&out.stdout).unwrap();
    meta["packages"].as_array().unwrap().clone()
}

#[test]
fn no_crate_is_publishable_and_the_only_binaries_are_the_three_programs() {
    // §FS-interfaces.6's example: no Rust program can link Akoe, and no agent has an Akoe tool.
    let packages = packages();
    assert!(
        packages.iter().any(|p| p["name"] == "akoe-ledger"),
        "the workspace was read: {packages:?}"
    );
    for p in &packages {
        // `publish = false` reads as an empty registry list.
        assert_eq!(
            p["publish"],
            serde_json::json!([]),
            "{} is publishable",
            p["name"]
        );
    }
    let bins: BTreeSet<&str> = packages
        .iter()
        .flat_map(|p| p["targets"].as_array().unwrap())
        .filter(|t| t["kind"].as_array().unwrap().iter().any(|k| k == "bin"))
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(bins, BTreeSet::from(PROGRAMS), "the binaries Akoe builds");
    let mcp: Vec<String> = packages
        .iter()
        .flat_map(|p| p["dependencies"].as_array().unwrap())
        .filter_map(|d| d["name"].as_str())
        .filter(|name| name.to_lowercase().contains("mcp"))
        .map(str::to_owned)
        .collect();
    assert!(mcp.is_empty(), "an MCP library: {mcp:?}");
}
