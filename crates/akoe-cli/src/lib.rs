//! `akoe`: the command line for programs and people, and Akoe's own status row
//! (§FS-interfaces.4, §FS-interfaces.7, §AR-crates.1).
//!
//! Each command builds one `akoe-rpc` request, sends it on the socket its
//! method belongs to, and renders the answer ([`program`], [`reading`],
//! [`person`], [`pair`], [`attention`]). The exits are `akoe_rpc::exit`'s,
//! and the rules behind them are the answers' own (`exit_code` on the answers,
//! and `akoe_rpc::ClientError::exit_code`), so it holds no rule of its own
//! (§AR-rpc.3); [`report`] renders them.
//!
//! A client: `akoe-rpc` and the model only, which `tests/client_deps.rs`
//! asserts from `cargo metadata`.

pub mod args;
pub mod attention;
pub mod pair;
pub mod person;
pub mod program;
pub mod reading;
pub mod report;

use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::PathBuf;

use clap::Parser;
use clap::error::ErrorKind;
use serde::Serialize;

use akoe_rpc::{Call, Client, exit};

use crate::args::{Cli, Command, ConfigCommand};
use crate::report::{Style, Who, error_line, one_line, print_json};

/// Where a run reads and writes, so a test can run `akoe` in process.
pub struct Io<'a> {
    /// stdout: answers.
    pub out: &'a mut dyn Write,
    /// stderr: diagnoses and a person's prompts.
    pub err: &'a mut dyn Write,
    /// stdin: a person's answers to `pair`.
    pub input: &'a mut dyn BufRead,
    /// Whether stdin is a terminal, so a secret is typed without echo.
    pub terminal: bool,
    /// The file `$EPHOR_ANSWER` names, which `akoe attention` writes.
    pub answer_file: Option<PathBuf>,
}

/// One run: the client, where it writes, and the command as typed.
pub struct Run<'a, 'io> {
    /// The client of `akoed`'s sockets.
    pub client: &'a Client,
    /// Where it writes.
    pub io: &'a mut Io<'io>,
    /// The command as a shell would take it back, for the `sudo` hint.
    pub command: String,
}

impl Run<'_, '_> {
    /// Calls `call`, prints its answer in `style` and exits by `exit_of`; an
    /// error prints its line and exits by its code.
    pub fn render<C: Call>(
        &mut self,
        who: &Who,
        call: C,
        style: Style,
        exit_of: impl Fn(&C::Answer) -> u8,
    ) -> u8 {
        match self.client.call(call) {
            Ok(answer) => self.print(&answer, style, exit_of(&answer)),
            Err(e) => self.fail(who, &e),
        }
    }

    /// Prints `value` and gives `code`, or a failure to print.
    pub fn print<T: Serialize>(&mut self, value: &T, style: Style, code: u8) -> u8 {
        match print_json(self.io.out, value, style) {
            Ok(()) => code,
            Err(e) => {
                self.say(&format!("akoe: failed to print the answer: {e}"));
                exit::INTERNAL
            }
        }
    }

    /// Prints an error's line and gives its exit.
    pub fn fail(&mut self, who: &Who, e: &akoe_rpc::ClientError) -> u8 {
        let (line, code) = error_line(who, e, &self.command);
        self.say(&line);
        code
    }

    /// Prints one line on stderr, its control characters escaped
    /// (§FS-interfaces.4.5).
    pub fn say(&mut self, line: &str) {
        let _ = writeln!(self.io.err, "{}", one_line(line));
    }

    /// Prints a usage line and exits 64.
    pub fn usage_error(&mut self, line: &str) -> u8 {
        self.say(line);
        exit::USAGE
    }
}

/// Runs `akoe` with its arguments, its program name first, and gives the exit
/// code (§FS-interfaces.4). A usage error exits 64, never 2, which means
/// refused.
pub fn run(args: Vec<OsString>, client: &Client, io: &mut Io<'_>) -> u8 {
    let typed: Vec<String> = args
        .iter()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(e) => return clap_exit(&e, io),
    };
    let mut run = Run {
        client,
        io,
        command: report::command_line(&typed),
    };
    dispatch(cli.command, &mut run)
}

fn clap_exit(e: &clap::Error, io: &mut Io<'_>) -> u8 {
    match e.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            let _ = write!(io.out, "{}", e.render());
            exit::OK
        }
        _ => {
            let _ = write!(io.err, "{}", e.render());
            exit::USAGE
        }
    }
}

fn dispatch(command: Command, run: &mut Run<'_, '_>) -> u8 {
    match command {
        Command::Send(a) => program::send(run, a),
        Command::Thread {
            account,
            conversation,
        } => program::thread(run, account, conversation),
        Command::Operation {
            account,
            key,
            number,
        } => program::operation(run, account, key, number),
        Command::Wait { account, after } => program::wait(run, account, after),
        Command::Status => reading::status(run),
        Command::Attention => reading::attention(run),
        Command::Config {
            what: ConfigCommand::Show,
        } => reading::config_show(run),
        Command::Config {
            what: ConfigCommand::Sources,
        } => reading::config_sources(run),
        Command::Pair { account } => pair::pair(run, account),
        person => person::run(run, person),
    }
}
