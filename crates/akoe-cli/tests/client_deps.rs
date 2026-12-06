//! The clients depend on no store, adapter or network library, so a client
//! cannot grow a way around `akoed` (§AR-crates.1).
//!
//! It reads the workspace's manifests with `cargo metadata --no-deps`, follows
//! each client's normal dependencies through the workspace, and refuses any
//! crate of the daemon's side, any adapter (every `akoe-net*` crate, the ones
//! still to come included), the test kit, or a direct dependency on a network
//! or storage library, anywhere on that path. The test kit and its stub daemon
//! stay dev-dependencies, which a built client never links.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

const CLIENTS: [&str; 2] = ["akoe-cli", "akoe-forge"];

/// Every adapter crate, and the adapter traits, start with this.
const ADAPTERS: &str = "akoe-net";

const FORBIDDEN: [&str; 17] = [
    "akoe-daemon",
    "akoe-testkit",
    "akoe-store",
    "akoe-ledger",
    "akoe-units",
    "akoe-config",
    "akoe-net",
    "akoe-net-fake",
    "akoe-net-mail",
    "rusqlite",
    "async-imap",
    "lettre",
    "mail-parser",
    "rustls",
    "tokio-rustls",
    "tokio",
    "async-trait",
];

#[test]
fn the_clients_reach_no_store_adapter_or_network_library() {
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
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut normal_deps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for package in meta["packages"].as_array().unwrap() {
        let deps = package["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["kind"].is_null())
            .map(|d| d["name"].as_str().unwrap().to_owned())
            .collect();
        normal_deps.insert(package["name"].as_str().unwrap().to_owned(), deps);
    }
    for client in CLIENTS {
        let mut seen = BTreeSet::new();
        let mut todo = vec![client.to_owned()];
        while let Some(name) = todo.pop() {
            let Some(deps) = normal_deps.get(&name) else {
                continue;
            };
            for dep in deps {
                assert!(
                    !FORBIDDEN.contains(&dep.as_str()) && !dep.starts_with(ADAPTERS),
                    "{client} reaches {dep} through {name}"
                );
                if seen.insert(dep.clone()) {
                    todo.push(dep.clone());
                }
            }
        }
        assert!(
            seen.contains("akoe-rpc"),
            "{client} should speak the socket protocol"
        );
    }
}
