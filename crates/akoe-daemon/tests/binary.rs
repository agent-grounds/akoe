//! `cargo test --workspace` builds `akoed`, which the end-to-end suite starts
//! from the target directory (§AR-testing.4).

#[test]
fn akoed_is_built() {
    assert!(std::path::Path::new(env!("CARGO_BIN_EXE_akoed")).is_file());
}
