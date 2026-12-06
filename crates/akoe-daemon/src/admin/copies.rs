//! `backup` and `restore`: a consistent copy of every account's store, and a
//! copy put back in place (§FS-record.2.3, §AR-store.5).
//!
//! A backup writes `<dir>/<account>/store.sqlite` for every running account,
//! each on its actor with `VACUUM INTO` while `akoed` runs, and refuses before
//! writing any when one of them already exists. Sessions are not in it: none
//! is in a store. A restore puts back the copy of each configured account the
//! directory holds, with that account's actor stopped, and starts it again;
//! the store marks it restored, so it admits nothing new until a person runs
//! `release-restore` (§AR-ledger.2). Every other account keeps answering. The
//! directory is the person's, made absolute by `akoe` (§FS-interfaces.7.1).
//! A backup waits for a `reload`, `restore` or pairing under way, so it never
//! misses an account out for a restart, and refuses, writing nothing, while
//! an account's store is not open; a restore whose account's actor is
//! still busy after the bounded wait leaves that account running as it was,
//! its store untouched, and answers it as not restored. An account whose
//! store does not open after the restore stays declared as not open
//! (§AR-overview.5.1). Once `akoed`'s stop has begun neither changes or
//! copies anything, and a restore under way puts no actor in place; either is
//! answered `unavailable` (§AR-overview.5.1).

use std::path::{Path, PathBuf};

use akoe_model::AccountName;
use akoe_rpc::RpcError;
use akoe_rpc::answer_admin::FilesAnswer;
use akoe_rpc::request::{BackupRequest, RestoreRequest};
use akoe_store::{STORE_FILE, Store};

use super::{RESHAPE, refused, restart_wait, still_busy};
use crate::actor;
use crate::daemon::{Unopened, stopping};
use crate::log::Line;
use crate::server::Ctx;
use crate::startup;

/// Where `backup` writes `account`'s copy under `dir`, and where `restore`
/// reads it.
pub fn copy_path(dir: &Path, account: &AccountName) -> PathBuf {
    dir.join(account.as_str()).join(STORE_FILE)
}

/// `backup`: copy every account's record (§FS-record.2.3).
pub async fn backup(ctx: &Ctx, req: BackupRequest) -> Result<FilesAnswer, RpcError> {
    let dir = absolute(&req.directory)?;
    // Every account is in place: none is out for a restart while this holds.
    let _reshaping = RESHAPE.lock().await;
    let accounts = ctx.daemon.in_place()?;
    if let Some(u) = ctx.daemon.unopened().first() {
        // §FS-interfaces.7.1: a backup never leaves an account out of the copy.
        return Err(RpcError::internal(format!(
            "{}: {}, so it cannot be copied; nothing written",
            u.account.name, u.why
        )));
    }
    let files: Vec<PathBuf> = accounts.iter().map(|a| copy_path(&dir, a.name())).collect();
    if let Some(taken) = files.iter().find(|f| f.exists()) {
        return Err(refused(format!(
            "{} already exists; nothing written",
            taken.display()
        )));
    }
    for (account, file) in accounts.iter().zip(&files) {
        let dest = file.clone();
        account
            .run(move |a| {
                let now = a.now();
                a.store.backup_to(&dest, now)
            })
            .await?
            .map_err(|e| RpcError::internal(format!("{}: the copy failed: {e}", account.name())))?;
        Line::new("backed up").account(account.name()).info();
    }
    Ok(FilesAnswer { files })
}

/// `restore`: put a copy in place (§FS-record.2.3).
pub async fn restore(ctx: &Ctx, req: RestoreRequest) -> Result<FilesAnswer, RpcError> {
    let dir = absolute(&req.directory)?;
    let _reshaping = RESHAPE.lock().await;
    let daemon = &ctx.daemon;
    let config = daemon.config();
    let copies: Vec<_> = config
        .accounts
        .iter()
        .map(|a| (a, copy_path(&dir, &a.name)))
        .filter(|(_, copy)| copy.is_file())
        .collect();
    if copies.is_empty() {
        return Err(refused(format!(
            "{} holds no copy of a configured account's store; nothing restored",
            dir.display()
        )));
    }
    let names: Vec<AccountName> = copies.iter().map(|(a, _)| a.name.clone()).collect();
    let (mut files, mut started, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    let mut unopened = Vec::new();
    let mut busy: Vec<AccountName> = Vec::new();
    for running in daemon.take(&names)? {
        if let Err(running) = running.stop_within(restart_wait()).await {
            // Its store is still open: the copy is not put under it.
            busy.push(running.handle.name().clone());
            failed.push(still_busy(running.handle.name(), "restored"));
            started.push(running);
        }
    }
    let layout = daemon.layout();
    let now = daemon.clock().now();
    for (account, copy) in copies.iter().filter(|(a, _)| !busy.contains(&a.name)) {
        let path = layout.record_dir(&account.name).join(STORE_FILE);
        match Store::restore(copy, &path, now) {
            Ok(_) => {
                Line::new("restored").account(&account.name).warn();
                files.push(path);
            }
            Err(e) => failed.push(format!("{}: the copy was not restored: {e}", account.name)),
        }
        // Started again either way, so the account answers what its store holds.
        let following = daemon.following(&account.name);
        match startup::open_account(
            layout,
            &config,
            account,
            daemon.clock(),
            daemon.kill(),
            following,
        ) {
            Ok(ctx) => started.push(actor::spawn(ctx, daemon.stop_signal())),
            Err(e) => {
                failed.push(e.to_string());
                unopened.push(Unopened {
                    account: (*account).clone(),
                    why: e.why_unopened(),
                    since: daemon.clock().now(),
                });
            }
        }
    }
    let Ok(left) = daemon.install((*config).clone(), started, unopened, false) else {
        return Err(stopping(
            "what the restore put in place its next start opens",
        ));
    };
    for left in left {
        left.stop().await;
    }
    if failed.is_empty() {
        Ok(FilesAnswer { files })
    } else {
        Err(RpcError::internal(failed.join("; ")))
    }
}

/// The directory as given, which must be absolute: `akoed` does not run in
/// the caller's working directory (§FS-interfaces.7.1).
fn absolute(dir: &Path) -> Result<PathBuf, RpcError> {
    if dir.is_absolute() {
        Ok(dir.to_owned())
    } else {
        Err(refused(format!(
            "{} is not an absolute directory; nothing done",
            dir.display()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_lies_under_its_account() {
        let dir = Path::new("/var/backups/akoe");
        let account: AccountName = "mail-me".parse().unwrap();
        assert_eq!(
            copy_path(dir, &account),
            Path::new("/var/backups/akoe/mail-me/store.sqlite")
        );
        assert!(absolute(Path::new("copies/today")).is_err());
    }
}
