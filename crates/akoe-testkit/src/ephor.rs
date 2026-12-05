//! The exact JSON ephor writes to `akoe-forge`'s stdin, built as ephor builds
//! it at the commit `tests/ephor.pin` names (§AR-testing.6, §AR-forge.1).
//!
//! ephor's out-of-process transport (its `src/forge/external.rs` and
//! FS-001-forge-interface.2 at 2a23f22a3a) serializes its `Request`, the
//! source's block verbatim as `config` with `project`, `tickets`, `user` where
//! it knows one and `timeout_seconds`, and adds each subcommand's own fields:
//! `target` and `text` for `reply`, `target` as the reported id for `settle`.
//! The capabilities probe is made with an empty `config`, no project and a
//! fixed 15-second budget (§FS-interfaces.1.3).

use serde_json::{Map, Value, json};

/// The ephor commit whose contract these requests follow (`tests/ephor.pin`).
pub const EPHOR_PIN: &str = "2a23f22a3a601674185d58ca0be5344a7c00a5b1";

/// The fixed budget of ephor's capabilities probe, in seconds.
pub const PROBE_TIMEOUT_SECONDS: u64 = 15;

/// ephor's default `provider_timeout_seconds`, used where a block sets none.
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 30;

/// A source's status.json block as `akoe config sources` proposes it
/// (§AR-forge.5): `provider`, `command`, `account`, `scope` and
/// `timeout_seconds`.
pub fn source_block(
    provider: &str,
    command: &str,
    account: &str,
    scope: &str,
    timeout_seconds: u64,
) -> Value {
    json!({
        "provider": provider,
        "command": command,
        "account": account,
        "scope": scope,
        "timeout_seconds": timeout_seconds,
    })
}

/// `akoe-forge capabilities`' stdin: the probe ephor makes before every fetch,
/// reply and dry run.
pub fn capabilities() -> Value {
    json!({
        "config": {},
        "project": "",
        "tickets": [],
        "timeout_seconds": PROBE_TIMEOUT_SECONDS,
    })
}

/// `akoe-forge messages`' stdin, for a source bound under `project` (empty for
/// a site source).
pub fn messages(block: &Value, project: &str) -> Value {
    Value::Object(base(block, project))
}

/// `akoe-forge reply`'s stdin: the descriptor handed back verbatim as
/// `target`, and the text as the person settled it.
pub fn reply(block: &Value, project: &str, target: &Value, text: &str) -> Value {
    let mut request = base(block, project);
    request.insert("target".into(), target.clone());
    request.insert("text".into(), json!(text));
    Value::Object(request)
}

/// `akoe-forge settle`'s stdin: the conversation's reported id as `target`, a
/// string where every other write sends an object.
pub fn settle(block: &Value, project: &str, id: &str) -> Value {
    let mut request = base(block, project);
    request.insert("target".into(), json!(id));
    Value::Object(request)
}

/// The same request, as ephor sends it once the site names the user's login.
pub fn with_user(mut request: Value, user: &str) -> Value {
    if let Some(r) = request.as_object_mut() {
        r.insert("user".into(), json!(user));
    }
    request
}

/// ephor's `Request`: the block verbatim, the context, and the timeout the
/// block raises where it sets a positive one.
fn base(block: &Value, project: &str) -> Map<String, Value> {
    let timeout = block
        .get("timeout_seconds")
        .and_then(Value::as_u64)
        .filter(|s| *s > 0)
        .unwrap_or(DEFAULT_TIMEOUT_SECONDS);
    let mut request = Map::new();
    request.insert("config".into(), block.clone());
    request.insert("project".into(), json!(project));
    request.insert("tickets".into(), json!([]));
    request.insert("timeout_seconds".into(), json!(timeout));
    request
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ephor_schema::EphorSchemas;

    fn block() -> Value {
        source_block("mail-me", "/usr/bin/akoe-forge", "mail-me", "all", 60)
    }

    #[test]
    fn every_request_is_one_ephor_schema_admits() {
        let schemas = EphorSchemas::load();
        let descriptor = json!({"akoe": 1, "account": "0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60",
            "conversation": 17, "generation": 3});
        for request in [
            capabilities(),
            messages(&block(), ""),
            reply(&block(), "", &descriptor, "Thanks, confirmed."),
            settle(&block(), "", "k1"),
            with_user(messages(&block(), "me"), "owner"),
        ] {
            schemas.check_forge("request", &request).unwrap();
        }
    }

    #[test]
    fn the_block_goes_verbatim_and_raises_the_timeout() {
        let r = settle(&block(), "", "k1");
        assert_eq!(r["config"], block());
        assert_eq!(r["target"], "k1");
        assert_eq!(r["timeout_seconds"], 60);
        let bare = json!({"provider": "wa-me-direct", "account": "wa-me", "scope": "direct"});
        assert_eq!(messages(&bare, "")["timeout_seconds"], 30);
        assert_eq!(capabilities()["config"], json!({}));
    }
}
