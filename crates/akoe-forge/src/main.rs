//! The `akoe-forge` binary: one subcommand, one request on stdin, one answer
//! on stdout, against the sockets `AKOE_SOCKET_DIR` names (§AR-forge.1).

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let client = akoe_rpc::Client::from_env();
    let printed = akoe_forge::run(&args, &mut io::stdin().lock(), &client);
    ExitCode::from(printed.emit(&mut io::stdout().lock(), &mut io::stderr().lock()))
}
