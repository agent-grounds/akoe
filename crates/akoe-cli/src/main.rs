//! The `akoe` binary (§FS-interfaces.4). A stub until the command line lands.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("akoe: not built yet");
    ExitCode::from(akoe_rpc::exit::INTERNAL)
}
