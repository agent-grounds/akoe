//! A person's commands on the admin socket, run as Akoe's own user with
//! `sudo -u akoe` (§FS-interfaces.7, §AR-overview.2).
//!
//! Each sends one request on `admin.sock` and prints the answer for the
//! person. `reset-identity` asks for the account's name to be typed again
//! first (§FS-names.4.3). A row key is passed on unparsed, since `akoed`
//! resolves its provider through its own configuration (§AR-rpc.2.2). A
//! directory is made absolute first, because `akoed` does not share the
//! caller's working directory.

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
            if !typed_again(run, &account) {
                run.say(&format!(
                    "{account}: reset-identity not confirmed; nothing changed"
                ));
                return exit::REFUSED;
            }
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

/// Asks for the account's name to be typed again before a reset, which
/// strands ephor's rows and drafts under the old ids (§FS-names.4.3); the end
/// of the input confirms nothing.
fn typed_again(run: &mut Run<'_, '_>, account: &akoe_model::AccountName) -> bool {
    let _ = write!(
        run.io.err,
        "Resetting {account} gives its conversations new ids, and ephor's rows and drafts \
         under the old ones are stranded. Type the account's name again to go on: "
    );
    let _ = run.io.err.flush();
    let mut line = String::new();
    match run.io.input.read_line(&mut line) {
        Ok(n) if n > 0 => line.trim() == account.as_str(),
        _ => false,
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
