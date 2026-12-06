//! A keeper's session beside its account's actor: each event committed on the
//! actor before the keeper may acknowledge it, the lease kept from the
//! receiving connection's evidence, and a gap recorded for a person
//! (§AR-networks.2, §AR-networks.3, §FS-record.3.4, §FS-record.3.5).
//!
//! The session runs in a task of its own, holding the keeper, and hands each
//! event to the actor, which writes it in its own transaction; only then does
//! [`akoe_net::sink::EventSink::commit`] return. No event says a connection
//! began, so the receiving connection is the one the session commits its
//! `Frontier` on: evidence on it before the frontier counts once the frontier
//! is in, and evidence naming any other connection counts for nothing
//! (§AR-networks.3.1). A session that ends loses the lease, and the task
//! reconnects with a backoff, never resending anything (§AR-overview.5). It
//! stops with the actor.

use std::collections::BTreeMap;
use std::time::Duration;

use akoe_model::message::Reaction;
use akoe_net::facts::WordsKept;
use akoe_net::lease::{ConnectionId, Frontier, LeaseStatus, MonoTime};
use akoe_net::observation::ObservedConversation;
use akoe_net::sink::{CommitError, KeeperEvent, PendingEvent, SessionEnd, event_channel};
use akoe_rpc::RpcError;
use akoe_units::Moment;

use super::observe::{owner, write};
use super::record::{self, Recording};
use super::stream::Cutter;
use crate::actor::{AccountCtx, WeakHandle};
use crate::kill::DaemonPoint;
use crate::log::Line;

/// The first wait before a session reconnects, doubled up to [`MAX_BACKOFF`].
const MIN_BACKOFF: Duration = Duration::from_millis(100);
/// The longest wait before a session reconnects.
const MAX_BACKOFF: Duration = Duration::from_secs(2);
/// How often an idle session looks whether its actor still runs.
const ALIVE: Duration = Duration::from_millis(500);
/// How many events may wait for the actor.
const EVENTS: usize = 16;

/// Starts `actor`'s keeper session, if the actor still holds its keeper.
pub fn start(actor: WeakHandle) {
    tokio::spawn(run(actor));
}

async fn run(actor: WeakHandle) {
    let Some(handle) = actor.upgrade() else {
        return;
    };
    let Ok(Some(mut keeper)) = handle.run(|ctx| ctx.adapters.keeper.take()).await else {
        return;
    };
    drop(handle);
    let mut backoff = MIN_BACKOFF;
    loop {
        let mut session = Session::default();
        let (sink, mut inbox) = event_channel(EVENTS);
        let end = {
            let played = keeper.run(sink);
            tokio::pin!(played);
            loop {
                tokio::select! {
                    end = &mut played => break Some(end),
                    Some(p) = inbox.recv() => session.commit(&actor, p).await,
                    () = tokio::time::sleep(ALIVE) => {
                        if actor.upgrade().is_none() {
                            break None;
                        }
                    }
                }
            }
        };
        let Some(end) = end else { return };
        let Some(handle) = actor.upgrade() else {
            return;
        };
        let receiving = session.receiving;
        let _ = handle
            .run(move |ctx| {
                if let (Some(lease), Some(c)) = (ctx.lease.as_mut(), receiving) {
                    lease.session_ended(c);
                }
            })
            .await;
        let why = match end {
            SessionEnd::Disconnected(_) => "disconnected",
            SessionEnd::CommitRefused(_) => "commit-refused",
        };
        Line::new("session ended")
            .account(actor.name())
            .outcome(why)
            .info();
        backoff = if session.caught_up {
            MIN_BACKOFF
        } else {
            (backoff * 2).min(MAX_BACKOFF)
        };
        tokio::time::sleep(backoff).await;
    }
}

/// One session's view of its connections (§AR-networks.3.1).
#[derive(Default)]
struct Session {
    receiving: Option<ConnectionId>,
    early: BTreeMap<ConnectionId, MonoTime>,
    caught_up: bool,
}

/// What the actor does with one event.
enum Apply {
    Evidence(ConnectionId, MonoTime),
    Frontier(Frontier, bool, Option<MonoTime>),
    Event(Box<KeeperEvent>),
    Nothing,
}

impl Session {
    fn plan(&mut self, event: KeeperEvent) -> Apply {
        match event {
            KeeperEvent::Lease { connection, at } if self.receiving == Some(connection) => {
                Apply::Evidence(connection, at)
            }
            KeeperEvent::Lease { connection, at } => {
                let newest = self.early.entry(connection).or_insert(at);
                *newest = (*newest).max(at);
                Apply::Nothing
            }
            KeeperEvent::Frontier(f) => {
                let fresh = self.receiving != Some(f.connection);
                self.receiving = Some(f.connection);
                self.caught_up = true;
                Apply::Frontier(f, fresh, self.early.remove(&f.connection))
            }
            other => Apply::Event(Box::new(other)),
        }
    }

    async fn commit(&mut self, actor: &WeakHandle, p: PendingEvent) {
        let Some(handle) = actor.upgrade() else {
            return p.refused(CommitError::Closed);
        };
        let apply = self.plan(p.event.clone());
        match handle.run(move |ctx| on_actor(ctx, apply)).await {
            Ok(Ok(())) => p.committed(),
            Ok(Err(e)) => p.refused(CommitError::Refused(e.message)),
            Err(_) => p.refused(CommitError::Closed),
        }
    }
}

/// How far the keeper vouches now: up to its frontier while it holds its
/// lease, and for nothing without it (§AR-overview.4.1).
pub(crate) fn moment(ctx: &AccountCtx) -> Moment {
    let vouched = match ctx.lease_status() {
        Some(LeaseStatus::Held(f)) => Some(f.position),
        _ => None,
    };
    Moment::new(ctx.now(), vouched)
}

fn on_actor(ctx: &mut AccountCtx, apply: Apply) -> Result<(), RpcError> {
    match apply {
        Apply::Nothing => Ok(()),
        Apply::Evidence(c, at) => {
            if let Some(lease) = ctx.lease.as_mut() {
                lease.evidence(c, at);
            }
            Ok(())
        }
        Apply::Frontier(f, fresh, early) => {
            if let Some(lease) = ctx.lease.as_mut() {
                if fresh {
                    lease.connected(f.connection);
                }
                lease.frontier(f);
                if let Some(at) = early {
                    lease.evidence(f.connection, at);
                }
            }
            let m = moment(ctx);
            if m.vouched.is_some() {
                check_streams(ctx, m)?;
            }
            Ok(())
        }
        Apply::Event(event) => event_on_actor(ctx, *event),
    }
}

fn event_on_actor(ctx: &mut AccountCtx, event: KeeperEvent) -> Result<(), RpcError> {
    let m = moment(ctx);
    match event {
        KeeperEvent::Received { venue, message } | KeeperEvent::OwnSent { venue, message } => {
            ctx.kill
                .reached_daemon(DaemonPoint::AfterReceiveBeforeCommit);
            let c = ObservedConversation {
                venue,
                selected: true,
                messages: vec![message],
                reactions: Vec::new(),
                revisions: Vec::new(),
                tombstones: Vec::new(),
            };
            write(ctx, None, &[c], m).map(|_| ())
        }
        KeeperEvent::Edited(rev) => {
            let on = rev.message.clone();
            in_tx(ctx, m, &on, |tx, how, key| {
                record::edits(tx, how, key, &[rev], &[])
            })
        }
        KeeperEvent::Deleted(t) => {
            let on = t.message.clone();
            in_tx(ctx, m, &on, |tx, how, key| {
                record::edits(tx, how, key, &[], &[t])
            })
        }
        KeeperEvent::Reaction(r) => reaction(ctx, m, r),
        KeeperEvent::Task { message, state } => in_tx(ctx, m, &message.clone(), |tx, _, key| {
            tx.set_task(key, &message, state)
                .map(|_| ())
                .map_err(super::failed)
        }),
        KeeperEvent::Gap(interval) => {
            let now = ctx.now();
            let tx = ctx.store.begin().map_err(super::failed)?;
            tx.add_gap(interval, now).map_err(super::failed)?;
            tx.commit().map_err(super::failed)?;
            if let Some(lease) = ctx.lease.as_mut() {
                lease.gap();
            }
            Line::new("gap found").account(ctx.name()).warn();
            Ok(())
        }
        KeeperEvent::PersonAlias { person, alias } => {
            let now = ctx.now();
            let tx = ctx.store.begin().map_err(super::failed)?;
            tx.add_person_alias(&person, &alias, now)
                .map_err(super::failed)?;
            tx.commit().map_err(super::failed)
        }
        KeeperEvent::Lease { .. } | KeeperEvent::Frontier(_) => Ok(()),
    }
}

fn reaction(ctx: &mut AccountCtx, m: Moment, r: Reaction) -> Result<(), RpcError> {
    let on = r.on.clone();
    in_tx(ctx, m, &on, |tx, how, key| {
        record::reaction(tx, how, key, None, &r)
    })
}

/// Runs `f` on the conversation that holds the message `on`, in one
/// transaction within the quota; a change to a message the record lacks
/// records nothing (§AR-store.2).
fn in_tx(
    ctx: &mut AccountCtx,
    m: Moment,
    on: &akoe_model::NativeId,
    f: impl FnOnce(
        &akoe_store::Tx<'_>,
        &Recording<'_>,
        akoe_model::ConversationKey,
    ) -> Result<(), RpcError>,
) -> Result<(), RpcError> {
    let owner = owner(ctx)?;
    let words = ctx.facts.as_ref().map_or(WordsKept::Record, |f| f.words);
    let quota = ctx.config.quota.map(|q| q.bytes);
    let how = Recording {
        account: &ctx.config,
        owner: &owner,
        words,
        scope: None,
        moment: m,
    };
    let tx = ctx.store.begin().map_err(super::failed)?;
    let Some((key, _)) = tx.observed_native(on).map_err(super::failed)? else {
        return Ok(());
    };
    f(&tx, &how, key)?;
    tx.commit_within(quota).map_err(super::failed)
}

/// Seals each stream's open unit whose close now holds as far as the account
/// vouches, or whose mode or scope changed (§AR-overview.4.1, §FS-names.6).
pub fn check_streams(ctx: &mut AccountCtx, m: Moment) -> Result<(), RpcError> {
    let owner = owner(ctx)?;
    let tx = ctx.store.begin().map_err(super::failed)?;
    for conv in tx.conversations().map_err(super::failed)? {
        if conv.canonical != conv.key {
            continue;
        }
        let cut = Cutter::load(&tx, &ctx.config, &owner, conv.key, None, m);
        if let Some(mut cutter) = cut.map_err(super::failed)? {
            cutter.check(&tx).map_err(super::failed)?;
        }
    }
    tx.commit().map_err(super::failed)
}
