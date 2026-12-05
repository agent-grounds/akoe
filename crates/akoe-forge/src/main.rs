//! The `akoe-forge` binary (§AR-forge.1). A stub until the forge lands.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("akoe-forge: not built yet");
    ExitCode::from(akoe_rpc::exit::USAGE)
}
