//! `akoe-forge`: maps ephor's forge protocol onto Akoe's sockets and adds
//! nothing of its own (§AR-forge, §AR-crates.1).
//!
//! ephor runs `akoe-forge <subcommand>` with one JSON request on stdin and
//! reads one JSON value from stdout (§AR-forge.1). `capabilities` answers
//! offline; `messages` asks `read.sock`, and `reply` and `settle` ask
//! `send.sock`, each through `akoe-rpc`'s client ([`request`], [`messages`],
//! [`reply`], [`settle`]). A failure is a non-zero exit and one line on
//! stderr naming the account ([`failure`]).
//!
//! A client: `akoe-rpc` and the model only, never a store, an adapter or a
//! network library, which `akoe-cli`'s `tests/client_deps.rs` asserts.

pub mod failure;
pub mod messages;
pub mod reply;
pub mod request;
pub mod settle;

use std::io::{Read, Write};

use serde::Serialize;

use akoe_rpc::request::{MessagesRequest, ReplyRequest, SettleRequest};
use akoe_rpc::{Client, exit};

use crate::failure::{Failure, Who};
use crate::request::{ForgeRequest, RequestError};

/// What `capabilities` declares, the same for every source and without
/// contacting `akoed`, since ephor probes it with an empty configuration
/// (§FS-interfaces.1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    /// Answers `messages`.
    pub messages: bool,
    /// Answers `reply`.
    pub replies: bool,
    /// The lookup comes before any freshness test (§FS-sending.5).
    pub reply_reconciliation: bool,
    /// Answers `settle`; an account with no act refuses when asked.
    pub settle: bool,
}

/// `akoe-forge capabilities`' answer.
pub const CAPABILITIES: Capabilities = Capabilities {
    messages: true,
    replies: true,
    reply_reconciliation: true,
    settle: true,
};

/// The four subcommands Akoe declares and answers (§FS-interfaces.1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subcommand {
    /// The offline probe.
    Capabilities,
    /// The units in the source's scope.
    Messages,
    /// A reply on a descriptor.
    Reply,
    /// Put a unit away at its network.
    Settle,
}

impl Subcommand {
    /// The subcommand ephor names `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "capabilities" => Some(Self::Capabilities),
            "messages" => Some(Self::Messages),
            "reply" => Some(Self::Reply),
            "settle" => Some(Self::Settle),
            _ => None,
        }
    }
}

/// What one run prints and how it exits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printed {
    /// The one JSON value for stdout, newline included.
    pub stdout: Option<String>,
    /// The one line for stderr, newline included.
    pub stderr: Option<String>,
    /// The exit code.
    pub code: u8,
}

impl Printed {
    fn answer<T: Serialize>(value: &T) -> Self {
        Self {
            stdout: Some(akoe_rpc::frame::line(value)),
            stderr: None,
            code: exit::OK,
        }
    }

    fn failure(f: Failure) -> Self {
        Self {
            stdout: None,
            stderr: Some(format!("{}\n", f.line)),
            code: f.code,
        }
    }

    fn usage(line: String) -> Self {
        Self {
            stdout: None,
            stderr: Some(format!("{line}\n")),
            code: exit::USAGE,
        }
    }

    /// Writes both streams and gives the exit code; an answer stdout cannot
    /// take is a failure.
    pub fn emit(&self, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
        if let Some(out) = &self.stdout
            && let Err(e) = stdout
                .write_all(out.as_bytes())
                .and_then(|()| stdout.flush())
        {
            let _ = writeln!(stderr, "akoe-forge: failed to print the answer: {e}");
            return exit::FORGE_FAILURE;
        }
        if let Some(err) = &self.stderr {
            let _ = stderr.write_all(err.as_bytes());
        }
        self.code
    }
}

/// Runs `akoe-forge` with the arguments after its name, reading the request
/// from `stdin` only for a subcommand that takes one (§AR-forge.1).
pub fn run(args: &[String], stdin: &mut dyn Read, client: &Client) -> Printed {
    let [name] = args else {
        return Printed::usage(
            "akoe-forge: takes one subcommand: capabilities, messages, reply or settle".into(),
        );
    };
    let Some(subcommand) = Subcommand::from_name(name) else {
        return Printed::usage(format!("akoe-forge: unsupported subcommand {name}"));
    };
    if subcommand == Subcommand::Capabilities {
        return Printed::answer(&CAPABILITIES);
    }
    let mut input = String::new();
    if let Err(e) = stdin.read_to_string(&mut input) {
        let why = format!("failed to read the request: {e}");
        return Printed::failure(Failure::new(&Who::Forge, why, exit::FORGE_FAILURE));
    }
    ask(subcommand, &input, client).unwrap_or_else(Printed::failure)
}

fn ask(subcommand: Subcommand, input: &str, client: &Client) -> Result<Printed, Failure> {
    let request = ForgeRequest::parse(input).map_err(|e| malformed(&Who::Forge, &e))?;
    let account = request.account().map_err(|e| malformed(&Who::Forge, &e))?;
    let who = Who::Account(account.clone());
    let fail = |e| Failure::from_client(&account, &e);
    match subcommand {
        Subcommand::Capabilities => Ok(Printed::answer(&CAPABILITIES)),
        Subcommand::Messages => {
            let scope = request.scope().map_err(|e| malformed(&who, &e))?;
            let call = MessagesRequest {
                account: account.clone(),
                scope,
            };
            let answer = client.call(call).map_err(fail)?;
            Ok(Printed::answer(&messages::conversations(answer)))
        }
        Subcommand::Reply => {
            let call = ReplyRequest {
                account: account.clone(),
                target: request.target().map_err(|e| malformed(&who, &e))?.clone(),
                text: request.text().map_err(|e| malformed(&who, &e))?.to_owned(),
            };
            let status = reply::answer(&account, client.call(call))?;
            Ok(Printed::answer(&status))
        }
        Subcommand::Settle => {
            let call = SettleRequest {
                account: account.clone(),
                scope: request.scope().map_err(|e| malformed(&who, &e))?,
                conversation: request.target_id().map_err(|e| malformed(&who, &e))?,
            };
            let done = settle::answer(&account, client.call(call))?;
            Ok(Printed::answer(&done))
        }
    }
}

/// A request `akoe-forge` cannot read: a failure, never an answer, so ephor
/// keeps a reply pending (§AR-forge.3).
fn malformed(who: &Who, e: &RequestError) -> Failure {
    Failure::new(who, format!("failed: {e}"), exit::FORGE_FAILURE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_rpc::SocketDir;

    fn offline() -> Client {
        Client::new(SocketDir::new("/nonexistent/akoe-forge-test"))
    }

    #[test]
    fn capabilities_answer_offline_and_other_subcommands_exit_64() {
        // §AR-forge.1's table.
        let p = run(&["capabilities".into()], &mut std::io::empty(), &offline());
        assert_eq!(
            p.stdout.as_deref(),
            Some(
                "{\"messages\":true,\"replies\":true,\"reply_reconciliation\":true,\"settle\":true}\n"
            )
        );
        assert_eq!(p.code, 0);
        let p = run(&["react".into()], &mut std::io::empty(), &offline());
        assert_eq!(p.code, 64);
        assert_eq!(
            p.stderr.as_deref(),
            Some("akoe-forge: unsupported subcommand react\n")
        );
        assert_eq!(run(&[], &mut std::io::empty(), &offline()).code, 64);
    }

    #[test]
    fn a_malformed_request_fails_naming_the_account_where_it_can() {
        let mut input = r#"{"config": {"account": "mail-me"}}"#.as_bytes();
        let p = run(&["messages".into()], &mut input, &offline());
        assert_eq!(p.code, 1);
        assert_eq!(
            p.stderr.as_deref(),
            Some("mail-me: failed: the request's config's scope is missing or not a string\n")
        );
        let p = run(&["reply".into()], &mut "{}".as_bytes(), &offline());
        assert_eq!(
            p.stderr.as_deref(),
            Some("akoe-forge: failed: the request carries no config object\n")
        );
    }
}
