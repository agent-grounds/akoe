//! The reply descriptor Akoe puts on a native thread or a stream's newest unit
//! (§AR-forge.4).
//!
//! It is the JSON object `{"akoe": 1, "account": "<account UUID>",
//! "conversation": <internal key>, "generation": <n>}`, which ephor hands back
//! verbatim. It names no network id and has no key `provider`, which ephor
//! reserves. `conversation` is the whole stream's key, never a unit's, and for
//! a merge the canonical conversation's, so both rows carry one descriptor.
//! It changes exactly when the generation does.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::generation::Generation;
use crate::ids::{AccountUuid, ConversationKey};

/// The descriptor version this Akoe writes and knows (§AR-forge.4).
pub const DESCRIPTOR_VERSION: u64 = 1;

/// A reply descriptor (§AR-forge.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyDescriptor {
    /// The descriptor's version, [`DESCRIPTOR_VERSION`].
    pub akoe: u64,
    /// The account's internal UUID; a pairing to another identity changes it.
    pub account: AccountUuid,
    /// The internal key of the conversation, whole stream or canonical merge.
    pub conversation: ConversationKey,
    /// The conversation's generation when the answer was built.
    pub generation: Generation,
}

/// Why a reply target is not a descriptor this Akoe can admit
/// (§AR-forge.3, §FS-interfaces.3.2).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DescriptorError {
    /// Its `akoe` version is not one this Akoe knows: refused, nothing sent.
    #[error("the reply target is of akoe version {0}, which this akoe does not know")]
    UnknownVersion(u64),
    /// It is not a descriptor at all.
    #[error("the reply target is not an akoe reply descriptor: {0}")]
    Malformed(String),
}

impl ReplyDescriptor {
    /// A current-version descriptor for `conversation` at `generation`.
    pub fn new(
        account: AccountUuid,
        conversation: ConversationKey,
        generation: Generation,
    ) -> Self {
        Self {
            akoe: DESCRIPTOR_VERSION,
            account,
            conversation,
            generation,
        }
    }

    /// Reads a reply target as ephor handed it back: its version first, so a
    /// descriptor of another version is told from one that is not a descriptor.
    pub fn from_value(target: &Value) -> Result<Self, DescriptorError> {
        let version = target
            .get("akoe")
            .and_then(Value::as_u64)
            .ok_or_else(|| DescriptorError::Malformed("no akoe version".to_owned()))?;
        if version != DESCRIPTOR_VERSION {
            return Err(DescriptorError::UnknownVersion(version));
        }
        serde_json::from_value(target.clone())
            .map_err(|e| DescriptorError::Malformed(e.to_string()))
    }

    /// The descriptor as a JSON value, as a unit carries it.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("a descriptor serializes")
    }

    /// The descriptor as compact JSON, keys in their fixed order.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a descriptor serializes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "0b6e6c1a-2f4e-4c8b-9a51-3d2f1e0c9b7a";

    fn d17(generation: u64) -> ReplyDescriptor {
        ReplyDescriptor::new(
            UUID.parse().unwrap(),
            ConversationKey(17),
            Generation(generation),
        )
    }

    #[test]
    fn the_specs_example_shape() {
        // §AR-forge.4: conversation 17 at generation 3.
        let json = d17(3).to_json();
        assert_eq!(
            json,
            format!(r#"{{"akoe":1,"account":"{UUID}","conversation":17,"generation":3}}"#)
        );
        assert!(!json.contains("provider"));
        let back = ReplyDescriptor::from_value(&serde_json::from_str(&json).unwrap()).unwrap();
        assert_eq!(back, d17(3));
    }

    #[test]
    fn it_changes_exactly_with_the_generation() {
        assert_ne!(d17(3).to_json(), d17(4).to_json());
        assert_eq!(d17(3).to_json(), d17(3).to_json());
    }

    #[test]
    fn another_version_is_told_from_garbage() {
        let v2 = serde_json::json!({"akoe": 2, "account": UUID, "conversation": 17, "x": 1});
        assert_eq!(
            ReplyDescriptor::from_value(&v2),
            Err(DescriptorError::UnknownVersion(2))
        );
        for bad in [
            serde_json::json!({"conversation": 17}),
            serde_json::json!("k1"),
            serde_json::json!({"akoe": 1, "account": UUID, "conversation": 17}),
            serde_json::json!({"akoe": 1, "account": UUID, "conversation": 17, "generation": 3,
                               "provider": "mail-me"}),
        ] {
            assert!(matches!(
                ReplyDescriptor::from_value(&bad),
                Err(DescriptorError::Malformed(_))
            ));
        }
    }
}
