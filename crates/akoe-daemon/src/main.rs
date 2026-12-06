//! The `akoed` binary (§AR-overview.1): start, serve the three sockets until
//! `SIGTERM` or `SIGINT`, and stop (§AR-overview.5).
//!
//! `akoed --version` prints the version and the test features it was built
//! with. Startup's errors name files, keys and accounts, never content
//! (§FS-privacy.2.3).

use std::process::ExitCode;

use akoe_daemon::startup::{self, Settings, StartError};
use akoe_daemon::{features, log, server};

/// `sysexits.h`: a usage error, a configuration error, an OS error.
const USAGE: u8 = 64;
const CONFIG: u8 = 78;
const OS: u8 = 71;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => {}
        [v] if v == "--version" => {
            let f = features();
            let f = if f.is_empty() {
                "none".to_owned()
            } else {
                f.join(",")
            };
            println!("akoed {} features={f}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("akoed: takes no arguments but --version");
            return ExitCode::from(USAGE);
        }
    }
    log::init();
    let settings = match Settings::from_env() {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("akoed: no runtime: {e}");
            return ExitCode::from(OS);
        }
    };
    runtime.block_on(async {
        match startup::start(settings).await {
            Ok(s) => {
                // The home's lock is held until serving ends (§AR-overview.5.1).
                let _lock = s.lock;
                server::serve(s.daemon, s.listeners, stopped()).await;
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        }
    })
}

fn fail(e: &StartError) -> ExitCode {
    eprintln!("akoed: {e}");
    ExitCode::from(match e {
        StartError::Kill(_) => USAGE,
        StartError::Config(_) => CONFIG,
        StartError::Store { .. }
        | StartError::Socket(_)
        | StartError::Running(_)
        | StartError::Lock { .. } => OS,
    })
}

/// Resolves on `SIGTERM` or `SIGINT`.
async fn stopped() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut term), Ok(mut int)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) else {
        // Without signals the daemon is stopped by SIGKILL alone.
        return std::future::pending().await;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
    }
}
