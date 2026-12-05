//! `cargo test --workspace` builds `akoe-forge`, which the end-to-end suite
//! runs as ephor does (§AR-testing.4, §AR-forge.1).

#[test]
fn akoe_forge_is_built() {
    assert!(std::path::Path::new(env!("CARGO_BIN_EXE_akoe-forge")).is_file());
}
