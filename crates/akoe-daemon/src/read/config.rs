//! `config-show` and `config-sources`: what each account declares and leaves
//! out, and what Akoe proposes for ephor's configuration (§AR-rpc.2,
//! §FS-record.7, §AR-forge.5).
//!
//! `config-show` answers, per account, its declared scopes with their start
//! dates, exclusions and archive folder, every room its record has seen with
//! the attention mode it is read in, the native threads whose parent room is
//! unknown (§FS-names.3.1), its allowed senders and `replies`, what its
//! network cannot report, stated in words from the adapter's facts
//! (§FS-record.6.3), and every acknowledged gap, listed for good
//! (§FS-record.3.4); an account whose store did not open, or one out for its
//! restart, answers what its file declares (§AR-overview.5.1). `config-sources` answers the printer's proposal
//! (`akoe-config`) with the rooms each account's record has seen.

use akoe_model::scope::RoomMode;
use akoe_model::{AccountName, AttentionMode, NativeId, Room};
use akoe_net::NetworkFacts;
use akoe_net::facts::EditReporting;
use akoe_rpc::RpcError;
use akoe_rpc::answer_read::{AccountConfig, ConfigShowAnswer, ConfigSourcesAnswer, RoomSeen};
use akoe_rpc::request::{ConfigShowRequest, ConfigSourcesRequest};
use akoe_rpc::views::GapView;
use akoe_store::ConversationVenue;

use super::failed;
use crate::actor::AccountCtx;
use crate::daemon::Seat;
use crate::server::Ctx;

/// `config-show` (§AR-rpc.2, §FS-record.7).
pub async fn config_show(ctx: &Ctx, _req: ConfigShowRequest) -> Result<ConfigShowAnswer, RpcError> {
    let mut accounts = Vec::new();
    for name in ctx.daemon.names() {
        // Reached at its own visit, so a slow account holds no other (§AR-overview.5.1).
        let Some(seat) = ctx.daemon.seat(&name) else {
            continue;
        };
        accounts.push(match seat {
            Seat::Open(account) => account.run(show).await??,
            Seat::Unopened(u) => declared(&u.account),
            Seat::Out(account) => declared(&account),
        });
    }
    Ok(ConfigShowAnswer { accounts })
}

/// What the file of an account whose store is not open declares, with
/// nothing its record would add (§AR-overview.5.1).
fn declared(account: &akoe_config::Account) -> AccountConfig {
    AccountConfig {
        account: account.name.clone(),
        network: account.network,
        scopes: account.scopes(),
        rooms_seen: Vec::new(),
        unsupported_threads: Vec::new(),
        senders: account.senders.clone(),
        replies: account.replies,
        cannot_report: crate::adapters::facts_without_adapter(account.network)
            .as_ref()
            .map(cannot_report)
            .unwrap_or_default(),
        acknowledged_gaps: Vec::new(),
    }
}

fn show(ctx: &mut AccountCtx) -> Result<AccountConfig, RpcError> {
    // The line is the network's, so an account not paired yet states it too
    // (§FS-record.6.3).
    let cannot = ctx.network_facts().as_ref().map(cannot_report);
    let tx = ctx.store.read().map_err(failed)?;
    let rooms_seen = tx
        .rooms_seen()
        .map_err(failed)?
        .into_iter()
        .map(|(room, _)| RoomMode {
            mode: mode_of(&ctx.config, &room),
            room,
        })
        .collect();
    let mut unsupported_threads: Vec<NativeId> = Vec::new();
    for key in tx.unsupported_threads().map_err(failed)? {
        if let ConversationVenue::Thread(id) = tx.conversation_known(key).map_err(failed)?.venue {
            unsupported_threads.push(id);
        }
    }
    let acknowledged_gaps = tx
        .gaps()
        .map_err(failed)?
        .into_iter()
        .filter(|g| g.acknowledged.is_some())
        .map(|g| GapView {
            id: g.id,
            interval: g.interval,
            acknowledged: true,
            receipt_until: g.receipt_until,
        })
        .collect();
    Ok(AccountConfig {
        account: ctx.config.name.clone(),
        network: ctx.config.network,
        scopes: ctx.config.scopes(),
        rooms_seen,
        unsupported_threads,
        senders: ctx.config.senders.clone(),
        replies: ctx.config.replies,
        cannot_report: cannot.unwrap_or_default(),
        acknowledged_gaps,
    })
}

/// The mode a room is read in: its account's choice, `all` unless chosen
/// (§FS-record.7.1, §FS-record.7.1.1).
fn mode_of(account: &akoe_config::Account, room: &Room) -> AttentionMode {
    account
        .attention
        .iter()
        .find(|r| &r.room == room)
        .map_or(AttentionMode::All, |r| r.mode)
}

/// The account's line of §FS-record.6.3's table, and what else its network
/// does not report, in words (§FS-record.6.3, §FS-interfaces.3.4).
pub fn cannot_report(facts: &NetworkFacts) -> Vec<String> {
    let mut out = Vec::new();
    let mut said = |what: &str, how: EditReporting, never: &str, unreported: &str| match how {
        EditReporting::Never => out.push(format!("{what}: none: {never}")),
        EditReporting::NotReported => out.push(format!("{what}: not reported: {unreported}")),
        EditReporting::Window(d) => out.push(format!(
            "{what} seen within {} days",
            d.as_secs() / (24 * 60 * 60)
        )),
        EditReporting::Live => {}
    };
    said(
        "edits",
        facts.edits,
        "a sent message is never edited",
        "an edit keeps the old words in the answer",
    );
    said(
        "deletions",
        facts.deletions,
        "a message is never deleted",
        "a message deleted from the server is no longer read, and leaves the answer unmarked",
    );
    if !facts.reports_reactions {
        out.push("reactions: not reported".to_owned());
    }
    if !facts.observes_attachments {
        out.push("attachments: not observed".to_owned());
    }
    out
}

/// `config-sources` (§AR-forge.5, §FS-interfaces.2.3).
pub async fn config_sources(
    ctx: &Ctx,
    _req: ConfigSourcesRequest,
) -> Result<ConfigSourcesAnswer, RpcError> {
    let mut seen: Vec<(Room, AccountName)> = Vec::new();
    for name in ctx.daemon.names() {
        let Some(Seat::Open(account)) = ctx.daemon.seat(&name) else {
            continue;
        };
        let rooms = account
            .run(|a| -> Result<Vec<Room>, RpcError> {
                let tx = a.store.read().map_err(failed)?;
                Ok(tx
                    .rooms_seen()
                    .map_err(failed)?
                    .into_iter()
                    .map(|(r, _)| r)
                    .collect())
            })
            .await??;
        seen.extend(rooms.into_iter().map(|r| (r, name.clone())));
    }
    let proposal = ctx.daemon.config().proposal();
    Ok(ConfigSourcesAnswer {
        sources: proposal.sources_json(),
        private_sources: proposal.private_json(),
        fallback_sources: proposal.fallback_json(),
        providers: proposal.providers_json(),
        rooms_seen: akoe_config::rooms_seen(seen)
            .into_iter()
            .map(|(room, accounts)| RoomSeen { room, accounts })
            .collect(),
    })
}
