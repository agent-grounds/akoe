//! ephor's request as `akoe-forge` reads it: the source's block verbatim as
//! `config`, of which it reads `account` and `scope` and never `provider`, and
//! each subcommand's `target` and `text` (§AR-forge.1, §FS-interfaces.1.2).
//!
//! The descriptor a reply hands back is passed on as it stands; `akoed` reads
//! it (§AR-forge.4). Only what a subcommand needs is read, so a reply needs no
//! `scope`, and everything else ephor sends (`project`, `tickets`, `user`,
//! `timeout_seconds`) is left alone.

use serde_json::{Map, Value};

use akoe_model::{AccountName, ConversationId, ScopeName};

/// Why a request cannot be read; a malformed request is a failure, never an
/// answer (§AR-forge.3).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    /// stdin is not one JSON object.
    #[error("the request is not one JSON object: {0}")]
    NotJson(String),
    /// No `config` object.
    #[error("the request carries no config object")]
    NoConfig,
    /// A key the subcommand needs is missing or not a string.
    #[error("the request's {0} is missing or not a string")]
    Missing(&'static str),
    /// A key is a string Akoe cannot read.
    #[error("the request's {what} cannot be read: {why}")]
    Unreadable {
        /// Which key.
        what: &'static str,
        /// Why not.
        why: String,
    },
    /// A reply carries no `target`.
    #[error("the request carries no target")]
    NoTarget,
}

/// One request from ephor.
#[derive(Debug, Clone, PartialEq)]
pub struct ForgeRequest {
    config: Map<String, Value>,
    target: Option<Value>,
    text: Option<Value>,
}

impl ForgeRequest {
    /// Reads stdin's request.
    pub fn parse(input: &str) -> Result<Self, RequestError> {
        let value: Value =
            serde_json::from_str(input).map_err(|e| RequestError::NotJson(e.to_string()))?;
        let Value::Object(mut request) = value else {
            return Err(RequestError::NotJson("not an object".to_owned()));
        };
        let Some(Value::Object(config)) = request.remove("config") else {
            return Err(RequestError::NoConfig);
        };
        Ok(Self {
            config,
            target: request.remove("target"),
            text: request.remove("text"),
        })
    }

    /// The block's `account` (§FS-interfaces.1.2).
    pub fn account(&self) -> Result<AccountName, RequestError> {
        read(self.config.get("account"), "config's account")
    }

    /// The block's `scope` (§FS-interfaces.1.2).
    pub fn scope(&self) -> Result<ScopeName, RequestError> {
        read(self.config.get("scope"), "config's scope")
    }

    /// `reply`'s `target`: the descriptor Akoe put on the thread, verbatim.
    pub fn target(&self) -> Result<&Value, RequestError> {
        self.target.as_ref().ok_or(RequestError::NoTarget)
    }

    /// `settle`'s `target`: the conversation's reported id (§AR-forge.6).
    pub fn target_id(&self) -> Result<ConversationId, RequestError> {
        read(self.target.as_ref(), "target")
    }

    /// `reply`'s `text`, as the person settled it.
    pub fn text(&self) -> Result<&str, RequestError> {
        self.text
            .as_ref()
            .and_then(Value::as_str)
            .ok_or(RequestError::Missing("text"))
    }
}

fn read<T>(value: Option<&Value>, what: &'static str) -> Result<T, RequestError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    let s = value
        .and_then(Value::as_str)
        .ok_or(RequestError::Missing(what))?;
    s.parse().map_err(|e: T::Err| RequestError::Unreadable {
        what,
        why: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_account_and_scope_and_never_provider() {
        // §FS-interfaces.1.2's example: two blocks, one account, two scopes.
        let r = ForgeRequest::parse(
            r#"{"config": {"provider": "wa-me-rooms", "command": "/usr/bin/akoe-forge",
                "account": "wa-me", "scope": "rooms"}, "project": "", "tickets": []}"#,
        )
        .unwrap();
        assert_eq!(r.account().unwrap().as_str(), "wa-me");
        assert_eq!(r.scope().unwrap().as_str(), "rooms");
        let no_provider =
            ForgeRequest::parse(r#"{"config": {"account": "wa-me", "scope": "rooms"}}"#).unwrap();
        assert_eq!(no_provider.account().unwrap().as_str(), "wa-me");
    }

    #[test]
    fn a_malformed_request_says_what_is_wrong() {
        assert!(matches!(
            ForgeRequest::parse("[]"),
            Err(RequestError::NotJson(_))
        ));
        assert_eq!(
            ForgeRequest::parse(r#"{"config": []}"#),
            Err(RequestError::NoConfig)
        );
        let r = ForgeRequest::parse(r#"{"config": {"account": "a b"}, "target": 7}"#).unwrap();
        assert!(matches!(r.account(), Err(RequestError::Unreadable { .. })));
        assert_eq!(r.scope(), Err(RequestError::Missing("config's scope")));
        assert_eq!(r.target_id(), Err(RequestError::Missing("target")));
        assert_eq!(r.text(), Err(RequestError::Missing("text")));
        assert_eq!(r.target().unwrap(), &Value::from(7));
    }
}
