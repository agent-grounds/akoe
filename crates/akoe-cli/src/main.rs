//! The `akoe` binary, against the sockets `AKOE_SOCKET_DIR` names, or
//! `/run/akoe` (§FS-interfaces.4, §AR-overview.2).

use std::io::{self, IsTerminal};
use std::process::ExitCode;

fn main() -> ExitCode {
    let client = akoe_rpc::Client::from_env();
    let stdin = io::stdin();
    let terminal = stdin.is_terminal();
    let mut io = akoe_cli::Io {
        out: &mut io::stdout().lock(),
        err: &mut io::stderr().lock(),
        input: &mut stdin.lock(),
        terminal,
        answer_file: std::env::var_os("EPHOR_ANSWER")
            .filter(|f| !f.is_empty())
            .map(Into::into),
    };
    ExitCode::from(akoe_cli::run(
        std::env::args_os().collect(),
        &client,
        &mut io,
    ))
}
