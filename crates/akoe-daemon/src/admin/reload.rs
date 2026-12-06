//! `reload`: apply a changed configuration, starting the accounts it adds,
//! stopping the ones it drops and restarting the ones it changes, while every
//! other account's actor runs on untouched (§AR-rpc.2, §FS-interfaces.7).
//!
//! The whole configuration is loaded and checked first; one that does not
//! load is refused and changes nothing (§FS-privacy.2.3.1). An account is
//! changed when its file says something else; an account that is not changed
//! keeps its actor, and is only told the owner's identities on its network
//! anew, which its scopes carry, since another account's address may have
//! moved them (§FS-names.4.2). A changed account's actor finishes
//! what it holds before its store is opened again, so an attempt in flight
//! records its outcome and recovery never sees it half done (§AR-ledger.4);
//! each account opened runs recovery as at start (§AR-overview.5). The wait
//! is bounded: an actor still busy after it is put back running as it was,
//! its old entry kept in the configuration so the next `reload` sees the file
//! changed again, and it is answered last as not restarted. An account whose
//! store does not open is answered last as a defect naming it, and stays
//! declared as not open; having no actor, it is started again by the next
//! `reload` (§AR-overview.5.1). Once `akoed`'s stop has begun a reload changes
//! nothing, and one under way puts no actor in place; either is answered
//! `unavailable` (§AR-overview.5.1).

use akoe_config::Config;
use akoe_model::AccountName;
use akoe_rpc::RpcError;
use akoe_rpc::answer_admin::ReloadAnswer;
use akoe_rpc::request::ReloadRequest;

use super::{RESHAPE, refused, restart_wait, still_busy};
use crate::daemon::{Daemon, Unopened, stopping};
use crate::log::Line;
use crate::server::Ctx;
use crate::startup;
use crate::{actor, read};

/// `reload`: apply a changed configuration (§AR-rpc.2).
pub async fn reload(ctx: &Ctx, _req: ReloadRequest) -> Result<ReloadAnswer, RpcError> {
    let _reshaping = RESHAPE.lock().await;
    let new = Config::load(ctx.daemon.layout()).map_err(|e| {
        refused(format!(
            "the configuration is refused; nothing changed:\n{e}"
        ))
    })?;
    apply(&ctx.daemon, new).await
}

/// Which accounts `new` starts, stops and changes against what runs.
pub(super) fn diff(old: &Config, running: &[AccountName], new: &Config) -> ReloadAnswer {
    let mut answer = ReloadAnswer::default();
    for account in &new.accounts {
        let name = account.name.clone();
        match old.account(&name) {
            Some(before) if running.contains(&name) => {
                // The file as written: the owner's identities each scope carries are not in it.
                if before.to_toml() != account.to_toml() {
                    answer.changed.push(name);
                }
            }
            _ => answer.started.push(name),
        }
    }
    answer.stopped = running
        .iter()
        .filter(|n| new.account(n).is_none())
        .cloned()
        .collect();
    answer
}

/// Puts `new` in place: stops what it drops or changes, opens what it adds or
/// changes, and leaves every other actor running.
pub(super) async fn apply(daemon: &Daemon, new: Config) -> Result<ReloadAnswer, RpcError> {
    let old = daemon.config();
    let running: Vec<AccountName> = daemon
        .in_place()?
        .iter()
        .map(|h| h.name().clone())
        .collect();
    let answer = diff(&old, &running, &new);
    let out: Vec<AccountName> = answer
        .stopped
        .iter()
        .chain(&answer.changed)
        .cloned()
        .collect();
    let (mut started, mut failed, mut unopened) = (Vec::new(), Vec::new(), Vec::new());
    let mut busy: Vec<AccountName> = Vec::new();
    // An item joined or left at a time no record keeps (§AR-rpc.2.4).
    let mut moved = false;
    for actor in daemon.take(&out)? {
        let name = actor.handle.name().clone();
        match actor.stop_within(restart_wait()).await {
            // A dropped account's items leave the list with it (§AR-rpc.2.4).
            Ok(listed) => moved |= listed && answer.stopped.contains(&name),
            Err(running) => {
                failed.push(still_busy(&name, "restarted"));
                busy.push(name);
                started.push(running);
            }
        }
    }
    for name in answer.started.iter().chain(&answer.changed) {
        let Some(account) = new.account(name).filter(|_| !busy.contains(name)) else {
            continue;
        };
        match startup::open_account(
            daemon.layout(),
            &new,
            account,
            daemon.clock(),
            daemon.kill(),
            daemon.following(name),
        ) {
            Ok(mut ctx) => {
                // An added account's items join the list, at times its record kept before.
                moved |= answer.started.contains(name) && read::lists_anything(&mut ctx);
                started.push(actor::spawn(ctx, daemon.stop_signal()));
            }
            Err(e) => {
                failed.push(e.to_string());
                unopened.push(Unopened {
                    account: account.clone(),
                    why: e.why_unopened(),
                    since: daemon.clock().now(),
                });
            }
        }
    }
    let kept: Vec<_> = new
        .accounts
        .iter()
        .filter(|a| !answer.started.contains(&a.name) && !answer.changed.contains(&a.name))
        .map(|a| (a.clone(), new.owner_identities(a.network)))
        .collect();
    // A busy actor runs on with the entry it was started with.
    let mut installed = new;
    for name in &busy {
        let Some(before) = old.account(name) else {
            continue;
        };
        match installed.accounts.iter_mut().find(|a| &a.name == name) {
            Some(entry) => *entry = before.clone(),
            None => installed.accounts.push(before.clone()),
        }
    }
    let Ok(gone) = daemon.install(installed, started, unopened, moved) else {
        // Each actor it opened is stopping, and ends once let go (§AR-overview.5.1).
        return Err(stopping(
            "the configuration was not put in place, and its next start loads it",
        ));
    };
    for gone in gone {
        gone.stop().await;
    }
    for (account, owner) in kept {
        // Reached by name at its own visit, so a slow one holds no other (§AR-overview.5.1).
        let Ok(handle) = daemon.account(&account.name) else {
            continue;
        };
        handle
            .run(move |a| {
                a.config = account;
                a.owner = owner;
            })
            .await?;
    }
    Line::new("reloaded")
        .count("started", answer.started.len() as u64)
        .count("stopped", answer.stopped.len() as u64)
        .count("changed", answer.changed.len() as u64)
        .info();
    if failed.is_empty() {
        Ok(answer)
    } else {
        Err(RpcError::internal(failed.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const MAIN: &str = "accounts = [\"mail-me\", \"mail-small\"]\n";

    fn mail(provider: &str, folder: &str) -> String {
        format!(
            "network = \"mail\"\n\n[mail]\naddress = \"{provider}@example.org\"\n\
             imap = {{ host = \"imap.example.org\" }}\n\n[[scope]]\nprovider = \"{provider}\"\n\
             folders = [\"{folder}\"]\nselection = \"all-delivered\"\n"
        )
    }

    fn config(main: &str, accounts: &[(&str, &str)]) -> Config {
        Config::from_texts(Path::new("/akoe"), Some(main), accounts).unwrap()
    }

    #[test]
    fn started_stopped_changed_and_the_rest_untouched() {
        let (me, small) = (mail("mail-me", "INBOX"), mail("mail-small", "INBOX"));
        let old = config(MAIN, &[("mail-me", &me), ("mail-small", &small)]);
        let running: Vec<AccountName> =
            vec!["mail-me".parse().unwrap(), "mail-small".parse().unwrap()];
        let shop = mail("mail-shop", "INBOX");
        let moved = mail("mail-small", "Orders");
        let new = config(
            "accounts = [\"mail-small\", \"mail-shop\"]\n",
            &[("mail-small", &moved), ("mail-shop", &shop)],
        );
        let names = |v: &[AccountName]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
        let d = diff(&old, &running, &new);
        assert_eq!(names(&d.started), ["mail-shop"]);
        assert_eq!(names(&d.stopped), ["mail-me"]);
        assert_eq!(names(&d.changed), ["mail-small"]);
        // Another account's address moves the owner's identities, and changes no file.
        let kept = config(
            "accounts = [\"mail-small\", \"mail-shop\"]\n",
            &[("mail-small", &small), ("mail-shop", &shop)],
        );
        let d = diff(&old, &running, &kept);
        assert!(d.changed.is_empty(), "{d:?}");
        assert_eq!(diff(&old, &running, &old), ReloadAnswer::default());
    }
}
