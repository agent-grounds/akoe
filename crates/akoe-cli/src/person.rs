//! A person's commands on the admin socket, run as Akoe's own user with
//! `sudo -u akoe` (§FS-interfaces.7, §AR-overview.2).
//!
//! Each sends one request on `admin.sock` and prints the answer for the
//! person. A row key is passed on unparsed, since `akoed` resolves its
//! provider through its own configuration (§AR-rpc.2.2). A directory is made
//! absolute first, because `akoed` does not share the caller's working
//! directory.

use std::path::{Path, PathBuf};

use akoe_rpc::exit;
use akoe_rpc::request::{
    AckGapRequest, BackupRequest, PurgeRequest, ReleaseRestoreRequest, ReloadRequest,
    ResetIdentityRequest, ResolveRequest, RestoreRequest, RetireRequest, UnitTarget,
};

use crate::Run;
use crate::args::{Command, UnitArgs};
use crate::report::{Style, Who};

/// Runs one of the person's commands; `pair` has its own module.
pub fn run(run: &mut Run<'_, '_>, command: Command) -> u8 {
    match command {
        Command::Retire(u) => match target(run, u) {
            Ok((who, target)) => run.render(&who, RetireRequest { target }, Style::Pretty, ok),
            Err(code) => code,
        },
        Command::Purge(u) => match target(run, u) {
            Ok((who, target)) => run.render(&who, PurgeRequest { target }, Style::Pretty, ok),
            Err(code) => code,
        },
        Command::Resolve {
            account,
            operation,
            finding,
        } => {
            let who = Who::Account(account.clone());
            let call = ResolveRequest {
                account,
                operation,
                finding: finding.into(),
            };
            run.render(&who, call, Style::Pretty, ok)
        }
        Command::AckGap {
            account,
            gap,
            receipt,
        } => {
            let who = Who::Account(account.clone());
            let call = AckGapRequest {
                account,
                gap,
                receipt_days: receipt,
            };
            run.render(&who, call, Style::Pretty, ok)
        }
        Command::ResetIdentity { account } => {
            let who = Who::Account(account.clone());
            run.render(&who, ResetIdentityRequest { account }, Style::Pretty, ok)
        }
        Command::Backup { directory } => match absolute(run, &directory) {
            Ok(directory) => run.render(&Who::Akoe, BackupRequest { directory }, Style::Pretty, ok),
            Err(code) => code,
        },
        Command::Restore { directory } => match absolute(run, &directory) {
            Ok(directory) => {
                run.render(&Who::Akoe, RestoreRequest { directory }, Style::Pretty, ok)
            }
            Err(code) => code,
        },
        Command::ReleaseRestore { account } => {
            let who = Who::Account(account.clone());
            run.render(&who, ReleaseRestoreRequest { account }, Style::Pretty, ok)
        }
        Command::Reload => run.render(&Who::Akoe, ReloadRequest {}, Style::Pretty, ok),
        other => run.usage_error(&format!("akoe: {other:?} is not a person's command")),
    }
}

/// Every answer of a person's command is done.
fn ok<T>(_: &T) -> u8 {
    exit::OK
}

/// `<account> <conversation>`, or one argument, ephor's row key as it stands.
fn target(run: &mut Run<'_, '_>, u: UnitArgs) -> Result<(Who, UnitTarget), u8> {
    match u.conversation {
        None => Ok((Who::Akoe, UnitTarget::Row { row: u.first })),
        Some(unit) => match u.first.parse::<akoe_model::AccountName>() {
            Ok(account) => Ok((
                Who::Account(account.clone()),
                UnitTarget::Unit { account, unit },
            )),
            Err(e) => Err(run.usage_error(&format!("akoe: {e}"))),
        },
    }
}

fn absolute(run: &mut Run<'_, '_>, directory: &Path) -> Result<PathBuf, u8> {
    std::path::absolute(directory).map_err(|e| {
        run.usage_error(&format!(
            "akoe: cannot resolve {}: {e}",
            directory.display()
        ))
    })
}
