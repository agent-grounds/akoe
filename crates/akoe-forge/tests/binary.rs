//! `akoe-forge` takes ephor's subcommands as one argument and declares the
//! same capabilities for every source without contacting `akoed`
//! (§AR-forge.1, §FS-interfaces.1.1, §FS-interfaces.1.3).

mod common;

use akoe_testkit::ephor;
use common::forge;
use serde_json::json;

#[test]
fn capabilities_answer_the_empty_probe_with_no_akoed() {
    // No socket exists in this directory: the probe must not need one.
    let nowhere = tempfile::tempdir().unwrap();
    let run = forge("capabilities", &ephor::capabilities(), nowhere.path());
    assert_eq!(run.code, 0);
    assert_eq!(
        run.json(),
        json!({"messages": true, "replies": true, "reply_reconciliation": true, "settle": true})
    );
}

#[test]
fn any_other_subcommand_exits_64() {
    let nowhere = tempfile::tempdir().unwrap();
    for sub in ["react", "notices", "pull-requests", "forge"] {
        let run = forge(sub, &ephor::capabilities(), nowhere.path());
        assert_eq!(run.code, 64, "{run:?}");
        assert_eq!(
            run.stderr,
            format!("akoe-forge: unsupported subcommand {sub}\n")
        );
    }
}
