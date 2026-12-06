//! Runs the built `akoe-forge` as ephor does, against a stub daemon, and holds
//! every answer it prints to ephor's vendored schema (§AR-testing.6,
//! §AR-forge.1).

#![allow(dead_code)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use akoe_testkit::ephor_schema::EphorSchemas;
use serde_json::Value;

/// What one run printed.
#[derive(Debug)]
pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    /// stdout as the one JSON value it must be.
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|e| panic!("{e}: {self:?}"))
    }
}

/// The schema entry each subcommand's answer is held to.
fn answer_def(subcommand: &str) -> Option<&'static str> {
    match subcommand {
        "capabilities" => Some("capabilities_response"),
        "messages" => Some("messages_response"),
        "reply" => Some("reply_response"),
        "settle" => Some("settle_response"),
        _ => None,
    }
}

/// Runs `akoe-forge <subcommand>` with `request` on stdin and the sockets in
/// `sockets`. An answer on stdout is validated against ephor's schema, and a
/// failure is checked to print nothing on stdout and one line on stderr.
pub fn forge(subcommand: &str, request: &Value, sockets: &Path) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_akoe-forge"))
        .arg(subcommand)
        .env("AKOE_SOCKET_DIR", sockets)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("akoe-forge starts");
    let mut stdin = child.stdin.take().unwrap();
    // A subcommand that reads no request may exit before the write lands.
    let _ = stdin.write_all(request.to_string().as_bytes());
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    let run = Run {
        code: out.status.code().expect("akoe-forge exits"),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    };
    if run.code == 0 {
        let def = answer_def(subcommand).expect("only a declared subcommand answers");
        assert!(
            run.stdout.ends_with('\n') && run.stdout.lines().count() == 1,
            "{run:?}"
        );
        EphorSchemas::load()
            .check_forge(def, &run.json())
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(run.stderr.is_empty(), "{run:?}");
    } else {
        assert!(run.stdout.is_empty(), "a failure prints no answer: {run:?}");
        assert_eq!(run.stderr.lines().count(), 1, "{run:?}");
    }
    run
}
