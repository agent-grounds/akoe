//! `akoe pair <account>`: the person's side of pairing, at a terminal
//! (§FS-interfaces.7, §FS-privacy.1, §AR-rpc.1).
//!
//! `akoed` streams progress: a QR payload or a pairing code to show, a prompt
//! to answer (a password is typed without echo), the activation's choices,
//! each saying what it leaves out, and the scope to confirm (§FS-record.7.2).
//! The prompts go to stderr and the answers come from stdin; no choice takes
//! effect before the person confirms, which `akoed` holds. The final answer,
//! the verified identity and the confirmed scope, is printed on stdout.

use std::fs::File;
use std::process::{Command, Stdio};

use akoe_model::AccountName;
use akoe_rpc::answer_admin::{Choice, PairProgress, PairReply};
use akoe_rpc::exit;
use akoe_rpc::request::PairRequest;

use crate::report::{Style, Who};
use crate::{Io, Run};

/// Pairs `account`, answering each prompt from the person.
pub fn pair(run: &mut Run<'_, '_>, account: AccountName) -> u8 {
    let who = Who::Account(account.clone());
    let client = run.client;
    let answer = {
        let io = &mut *run.io;
        client.pair(PairRequest { account }, |p| respond(io, p))
    };
    match answer {
        Ok(answer) => run.print(&answer, Style::Pretty, exit::OK),
        Err(e) => run.fail(&who, &e),
    }
}

/// The person's reply to one progress line, where it asks for one.
pub fn respond(io: &mut Io<'_>, progress: &PairProgress) -> Option<PairReply> {
    match progress {
        PairProgress::Qr { payload } => {
            let _ = writeln!(
                io.err,
                "Show this payload as a QR code and scan it:\n{payload}"
            );
            None
        }
        PairProgress::Code { code } => {
            let _ = writeln!(io.err, "Enter this pairing code on the phone: {code}");
            None
        }
        PairProgress::Prompt { question, secret } => {
            let _ = write!(io.err, "{question} ");
            let _ = io.err.flush();
            let text = if *secret && io.terminal {
                set_echo(false);
                let text = read_line(io);
                set_echo(true);
                let _ = writeln!(io.err);
                text
            } else {
                read_line(io)
            };
            Some(PairReply::Text {
                text: text.unwrap_or_default(),
            })
        }
        PairProgress::Choice(choice) => Some(PairReply::Chosen {
            ids: choose(io, choice),
        }),
        PairProgress::Confirm { scope, leaves_out } => {
            let shown = serde_json::to_string_pretty(scope).unwrap_or_default();
            let _ = writeln!(io.err, "The scope to confirm:\n{shown}");
            for left in leaves_out {
                let _ = writeln!(io.err, "It leaves out: {left}");
            }
            let _ = write!(io.err, "Confirm this scope? [y/N] ");
            let _ = io.err.flush();
            let yes = read_line(io).is_some_and(|a| matches!(a.trim(), "y" | "Y" | "yes"));
            Some(PairReply::Confirm { yes })
        }
    }
}

/// Asks until the person names options the choice has: by number or by id,
/// separated by spaces or commas; an empty answer keeps what is preselected.
fn choose(io: &mut Io<'_>, choice: &Choice) -> Vec<String> {
    let _ = writeln!(io.err, "Choose {}:", choice.topic);
    for (n, option) in choice.options.iter().enumerate() {
        let mark = if option.preselected { "x" } else { " " };
        let _ = write!(io.err, "  {}. [{mark}] {}", n + 1, option.label);
        if let Some(left) = &option.leaves_out {
            let _ = write!(io.err, " (leaves out {left})");
        }
        let _ = writeln!(io.err);
    }
    let preselected = || {
        choice
            .options
            .iter()
            .filter(|o| o.preselected)
            .map(|o| o.id.clone())
            .collect::<Vec<_>>()
    };
    loop {
        let many = if choice.multiple {
            "one or more"
        } else {
            "one"
        };
        let _ = write!(io.err, "Pick {many}; an empty answer keeps the marked: ");
        let _ = io.err.flush();
        let Some(answer) = read_line(io) else {
            return preselected();
        };
        let tokens: Vec<&str> = answer
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            return preselected();
        }
        let picked: Option<Vec<String>> = tokens.iter().map(|t| pick(choice, t)).collect();
        match picked {
            Some(ids) if choice.multiple || ids.len() == 1 => return ids,
            _ => {
                let _ = writeln!(io.err, "That is not {many} of the options above.");
            }
        }
    }
}

fn pick(choice: &Choice, token: &str) -> Option<String> {
    let by_number = token
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| choice.options.get(i));
    by_number
        .or_else(|| choice.options.iter().find(|o| o.id == token))
        .map(|o| o.id.clone())
}

/// One line from the person, without its newline; `None` once stdin ends.
fn read_line(io: &mut Io<'_>) -> Option<String> {
    let mut line = String::new();
    match io.input.read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim_end_matches(['\r', '\n']).to_owned()),
    }
}

/// Turns the terminal's echo off or on, for a password; a terminal `stty`
/// cannot reach is left as it is.
fn set_echo(on: bool) {
    let Ok(tty) = File::open("/dev/tty") else {
        return;
    };
    let _ = Command::new("stty")
        .arg(if on { "echo" } else { "-echo" })
        .stdin(tty)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}
