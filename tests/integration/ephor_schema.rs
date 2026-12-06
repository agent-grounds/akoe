//! What `akoe-forge` prints for a refused reply is a typed answer ephor's own
//! schema admits (§AR-testing.6, §AR-forge.3).
//!
//! The schemas are vendored under `tests/ephor/` from the ephor commit
//! `tests/ephor.pin` names, so the test reads nothing outside the repository.

use akoe_model::diagnosis::{Refusal, refused_note};

const FORGE: &str = "https://github.com/agent-grounds/ephor/schemas/forge/v1";
const ANSWER: &str = "https://github.com/agent-grounds/ephor/schemas/answer/v1";

fn schema(name: &str) -> serde_json::Value {
    let path = format!("{}/tests/ephor/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn a_refused_reply_is_a_typed_answer_ephor_admits() {
    let registry = jsonschema::Registry::new()
        .add(FORGE, schema("ephor-forge.schema.json"))
        .unwrap()
        .add(ANSWER, schema("ephor-answer.schema.json"))
        .unwrap()
        .prepare()
        .unwrap();
    let reply = serde_json::json!({"$ref": format!("{FORGE}#/$defs/reply_response")});
    let validator = jsonschema::options()
        .with_registry(&registry)
        .build(&reply)
        .unwrap();

    // §AR-rpc.3's example: slack-ag cannot send, and the reply exits 0 refused.
    let note = refused_note(&"slack-ag".parse().unwrap(), Refusal::CannotSend);
    assert_eq!(note, "slack-ag: this account cannot send; nothing sent");
    assert!(validator.is_valid(&serde_json::json!({"status": "refused", "note": note})));
    assert!(validator.is_valid(&serde_json::json!({"status": "accepted"})));
    assert!(!validator.is_valid(&serde_json::json!({"status": "refused"})));
}
