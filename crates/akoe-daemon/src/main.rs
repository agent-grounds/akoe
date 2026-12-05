//! The `akoed` binary (§AR-overview.1). A stub until the daemon lands.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("akoed: not built yet");
    ExitCode::from(akoe_rpc::exit::INTERNAL)
}
