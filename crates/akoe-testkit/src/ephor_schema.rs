//! ephor's forge and answer schemas, vendored under `tests/ephor/` from the
//! commit `tests/ephor.pin` names, as validators every printed answer is held
//! to (§AR-testing.6).
//!
//! `tests/ephor/PROVENANCE` says where the two files come from. They are
//! compiled in, so a test reads nothing outside the repository. Each forge
//! answer is checked against its `$defs` entry (`reply_response`,
//! `settle_response`, …), and the envelope `akoe attention` writes against the
//! answer schema's root.

use jsonschema::{Registry, Validator};
use serde_json::{Value, json};

/// The forge schema's `$id`.
pub const FORGE_ID: &str = "https://github.com/agent-grounds/ephor/schemas/forge/v1";

/// The answer schema's `$id`.
pub const ANSWER_ID: &str = "https://github.com/agent-grounds/ephor/schemas/answer/v1";

const FORGE_SCHEMA: &str = include_str!("../../../tests/ephor/ephor-forge.schema.json");
const ANSWER_SCHEMA: &str = include_str!("../../../tests/ephor/ephor-answer.schema.json");

/// The two vendored schemas, ready to validate.
#[derive(Debug)]
pub struct EphorSchemas {
    registry: Registry<'static>,
}

impl EphorSchemas {
    /// Loads both schemas; the vendored files are known to parse.
    pub fn load() -> Self {
        let forge: Value = serde_json::from_str(FORGE_SCHEMA).expect("the forge schema parses");
        let answer: Value = serde_json::from_str(ANSWER_SCHEMA).expect("the answer schema parses");
        let registry = Registry::new()
            .add(FORGE_ID, forge)
            .expect("the forge schema registers")
            .add(ANSWER_ID, answer)
            .expect("the answer schema registers")
            .prepare()
            .expect("the schemas resolve");
        Self { registry }
    }

    /// A validator for the forge schema's `$defs/<def>`, such as
    /// `reply_response`.
    pub fn forge(&self, def: &str) -> Validator {
        self.build(&json!({"$ref": format!("{FORGE_ID}#/$defs/{def}")}))
    }

    /// A validator for the answer envelope `$EPHOR_ANSWER` holds.
    pub fn answer(&self) -> Validator {
        self.build(&json!({"$ref": ANSWER_ID}))
    }

    /// Checks `value` against the forge schema's `$defs/<def>`, saying every
    /// way it fails.
    pub fn check_forge(&self, def: &str, value: &Value) -> Result<(), String> {
        explain(&self.forge(def), value, def)
    }

    /// Checks `value` against the answer envelope.
    pub fn check_answer(&self, value: &Value) -> Result<(), String> {
        explain(&self.answer(), value, "answer envelope")
    }

    fn build(&self, schema: &Value) -> Validator {
        jsonschema::options()
            .with_registry(&self.registry)
            .build(schema)
            .expect("the schema reference resolves")
    }
}

fn explain(validator: &Validator, value: &Value, what: &str) -> Result<(), String> {
    let errors: Vec<String> = validator
        .iter_errors(value)
        .map(|e| e.to_string())
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{value} is not a valid {what}: {}",
            errors.join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_reply_passes_and_one_without_a_note_does_not() {
        let s = EphorSchemas::load();
        let refused = json!({"status": "refused", "note": "mail-me: stale; nothing sent"});
        s.check_forge("reply_response", &refused).unwrap();
        let bare = json!({"status": "refused"});
        assert!(s.check_forge("reply_response", &bare).is_err());
        s.check_forge("settle_response", &json!({})).unwrap();
        s.check_answer(&json!({"v": 1, "matters": []})).unwrap();
        assert!(s.check_answer(&json!({"v": 2})).is_err());
    }
}
