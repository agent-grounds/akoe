//! Runs the built `akoe` against a stub daemon's sockets, as a program or a
//! person runs it (§AR-rpc.3, §FS-interfaces.4).

#![allow(dead_code)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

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

/// Runs `akoe <args>` with the sockets in `sockets`, `input` on stdin and
/// `env` set.
pub fn akoe_with(args: &[&str], sockets: &Path, input: &str, env: &[(&str, &Path)]) -> Run {
    let mut command = Command::new(env!("CARGO_BIN_EXE_akoe"));
    command
        .args(args)
        .env("AKOE_SOCKET_DIR", sockets)
        .env_remove("EPHOR_ANSWER")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        command.env(k, v);
    }
    let mut child = command.spawn().expect("akoe starts");
    let mut stdin = child.stdin.take().unwrap();
    let _ = stdin.write_all(input.as_bytes());
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    Run {
        code: out.status.code().expect("akoe exits"),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

/// Runs `akoe <args>` with the sockets in `sockets` and nothing on stdin.
pub fn akoe(args: &[&str], sockets: &Path) -> Run {
    akoe_with(args, sockets, "", &[])
}

/// Parses `s`, for fixtures.
pub fn p<T: std::str::FromStr>(s: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    s.parse().unwrap()
}
