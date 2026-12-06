//! Pairing a mail account by app password (§FS-privacy.1, §FS-record.7.2,
//! §FS-names.4.1, §AR-rpc.1.1).
//!
//! In order: the provider name, asked only of an account no scope names yet,
//! since a provider is never derived from the account's name
//! (§FS-interfaces.1.2.1); the app password, typed without echo and never on
//! a command line; the login over TLS with the server's certificate
//! verified, which lists the folders; the account's recorded identity, which
//! must be the one the store already holds, if any; the activation's choices;
//! the confirmation. A no, or any refusal on the way, writes nothing. After a
//! yes the account's file, its secret and the store's identity are written,
//! and the account's actor takes its new configuration in place, so the
//! account reads from its next request; other edits waiting in the files
//! stay waiting for `reload`.

use akoe_config::{Config, Layout};
use akoe_model::scope::NetworkScope;
use akoe_model::{AccountName, Network, PersonId, ProviderName, Scope, ScopeName};
use akoe_net_mail::pairing;
use akoe_rpc::RpcError;
use akoe_rpc::answer_admin::{PairAnswer, PairProgress, PairReply};
use akoe_store::IdentityCheck;

use super::{choices, not_in_this_build, off_script, refused, text, write};
use crate::actor::{AccountCtx, AccountHandle};
use crate::adapters;
use crate::admin::{RESHAPE, store_failed};
use crate::log::Line;
use crate::server::{Ctx, PairIo};

/// Pairs the mail account `account`, as the files on disk declare it.
pub(super) async fn pair(
    ctx: &Ctx,
    disk: &Config,
    account: akoe_config::Account,
    io: &mut PairIo<'_>,
) -> Result<PairAnswer, RpcError> {
    let name = account.name.clone();
    if account.sources.len() > 1 {
        return Err(not_in_this_build(
            "pairing a mail account split into scopes",
        ));
    }
    let existing = account.sources.first().cloned();
    let provider = match &existing {
        Some(s) => s.provider.clone(),
        None => ask_provider(io, disk).await?,
    };
    let password = text(io, format!("App password for {name}:"), true).await?;
    if password.is_empty() {
        return Err(refused("no app password was typed; nothing written"));
    }
    let settings = adapters::mail_settings(&account, password.clone())
        .map_err(|why| refused(format!("{why}; nothing written")))?;
    let listed = pairing::verify(&settings)
        .await
        .map_err(|e| refused(format!("{e}; nothing written")))?;
    Line::new("pairing verified")
        .account(&name)
        .count("folders", listed.len() as u64)
        .info();
    let identity = address(&account)?;
    check_identity(&ctx.daemon.to_change(&name)?, &identity).await?;
    let today = ctx.daemon.clock().now().date();
    let picked = choices::ask(io, &listed, existing.as_ref().map(|s| &s.scope), today).await?;
    let scope_name: ScopeName = match &existing {
        Some(s) => s.scope.name.clone(),
        None => "all"
            .parse()
            .map_err(|_| RpcError::internal("the name all"))?,
    };
    let scope = Scope {
        name: scope_name.clone(),
        version: existing
            .as_ref()
            .map(|s| s.scope.version)
            .unwrap_or_default(),
        start_date: picked.start_date,
        owner: disk.owner_identities(Network::Mail),
        network: NetworkScope::Mail(picked.scope),
    };
    let mut activated = account.clone();
    let project = existing.and_then(|s| s.project);
    activated.activate(identity.clone(), provider, project, scope);
    let confirmed = activated
        .source(&scope_name)
        .map(|s| s.scope.clone())
        .ok_or_else(|| RpcError::internal("the activated scope is missing"))?;
    let confirm = PairProgress::Confirm {
        scope: confirmed.clone(),
        leaves_out: picked.leaves_out,
    };
    match io.ask(confirm).await? {
        PairReply::Confirm { yes: true } => {}
        PairReply::Confirm { yes: false } => {
            return Err(refused("the scope was not confirmed; nothing written"));
        }
        _ => return Err(off_script()),
    }
    let _reshaping = RESHAPE.lock().await;
    // The account as it runs now: a reload meanwhile may have restarted it,
    // and a stop begun meanwhile changes nothing (§AR-overview.5.1).
    let handle = ctx.daemon.to_change(&name)?;
    let layout = ctx.daemon.layout();
    let written = write::account_file(layout, &activated)?;
    write::secret(layout, &name, &password)
        .map_err(|e| RpcError::internal(format!("the secret was not written: {e}")))?;
    record_identity(&handle, identity.clone()).await?;
    take_in_place(ctx, &handle, &written, &name).await?;
    Line::new("paired").account(&name).info();
    Ok(PairAnswer {
        account: name,
        identity,
        scope: confirmed,
    })
}

/// Asks for the provider name of an account's first source, which must be
/// one no other source has (§FS-interfaces.1.2).
async fn ask_provider(io: &mut PairIo<'_>, disk: &Config) -> Result<ProviderName, RpcError> {
    let question = "This account has no source yet. Its provider name, the key ephor gives \
                    its rows for good:";
    let typed = text(io, question.to_owned(), false).await?;
    let typed = typed.trim();
    let provider: ProviderName = typed
        .parse()
        .map_err(|_| refused(format!("{typed:?} is not a provider name; nothing written")))?;
    if disk.source_by_provider(&provider).is_some() {
        return Err(refused(format!(
            "{provider} is already another source's provider; nothing written"
        )));
    }
    Ok(provider)
}

/// The identity a mail account pairs: its address (§FS-names.4.2).
fn address(account: &akoe_config::Account) -> Result<PersonId, RpcError> {
    account
        .mail
        .as_ref()
        .and_then(|m| m.address.parse().ok())
        .ok_or_else(|| RpcError::internal("the account's address is no identity"))
}

/// Refuses an identity other than the one the account's record holds: its
/// history must not be shown as another's (§FS-names.4.1).
async fn check_identity(handle: &AccountHandle, identity: &PersonId) -> Result<(), RpcError> {
    let held = handle
        .run(|a| a.store.read().and_then(|tx| tx.account()))
        .await?
        .map_err(store_failed)?
        .identity;
    match held {
        Some(other) if &other != identity => Err(refused(
            "this account's record belongs to another identity, and a new namespace for this \
             one is not in this build; nothing written",
        )),
        _ => Ok(()),
    }
}

/// Records the verified identity in the account's record, if it held none.
async fn record_identity(handle: &AccountHandle, identity: PersonId) -> Result<(), RpcError> {
    let check = handle
        .run(move |a| {
            let tx = a.store.begin()?;
            let check = tx.verify_identity(&identity)?;
            tx.commit()?;
            Ok(check)
        })
        .await?
        .map_err(store_failed)?;
    match check {
        IdentityCheck::First | IdentityCheck::Same => Ok(()),
        IdentityCheck::Different => Err(RpcError::internal(
            "the record's identity changed during the pairing",
        )),
    }
}

/// Puts the paired account's new entry in the running configuration and on
/// its actor, which builds its adapter again; every other account's entry
/// stays as it runs.
async fn take_in_place(
    ctx: &Ctx,
    handle: &AccountHandle,
    written: &Config,
    name: &AccountName,
) -> Result<(), RpcError> {
    let fresh = written
        .account(name)
        .cloned()
        .ok_or_else(|| RpcError::internal("the paired account is not in its file"))?;
    let mut next = (*ctx.daemon.config()).clone();
    match next.accounts.iter_mut().find(|a| &a.name == name) {
        Some(entry) => *entry = fresh.clone(),
        None => return Err(RpcError::internal("the paired account no longer runs")),
    }
    let owner = next.owner_identities(Network::Mail);
    let Ok(left) = ctx.daemon.install(next, Vec::new(), Vec::new(), false) else {
        return Err(crate::daemon::stopping(
            "the account's file and secret are written, and its next start uses them",
        ));
    };
    for left in left {
        left.stop().await;
    }
    let layout = ctx.daemon.layout().clone();
    handle.run(move |a| refit(a, fresh, owner, &layout)).await
}

/// The actor's state for the account's new configuration: a mail account is
/// a reader, so it holds no lease (§AR-networks.1).
fn refit(a: &mut AccountCtx, account: akoe_config::Account, owner: Vec<PersonId>, layout: &Layout) {
    let built = adapters::build(layout, &account, a.now());
    a.config = account;
    a.owner = owner;
    a.adapters = built.set;
    a.facts = built.facts;
    a.missing = built.missing;
    a.lease = None;
    #[cfg(feature = "fake-network")]
    {
        a.fake = built.fake;
    }
}
