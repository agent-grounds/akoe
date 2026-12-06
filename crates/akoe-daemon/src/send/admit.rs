//! One request through admission on the account's actor (§AR-ledger.2,
//! §AR-overview.4.2).
//!
//! Each visit to the actor runs the ledger's admission in one transaction,
//! the lookup first. What the visit cannot finish on the actor it hands back
//! with a shared sender, so the network is read off the actor:
//!
//! - `NeedsHeaders`: the newest message's headers are read on a connection of
//!   the sender's own, and admission runs again with them; a read that finds
//!   the message in no folder marks it gone, and admission runs again on the
//!   newest message still there; after a read that does not finish,
//!   admission runs once more, the lookup first, since another request may
//!   have been admitted meanwhile, and only one that would still be admitted
//!   is refused `HeadersUnread`, nothing admitted (§AR-networks.4);
//! - a stale refusal on mail: the newer message's words are read with
//!   `BODY.PEEK` to finish the diagnosis, which otherwise names its author
//!   and time (§AR-store.4).
//!
//! An admitted operation's attempt starts on the same visit
//! ([`super::attempt`]); a request identical to one in flight joins it.

use akoe_ledger::{Admission, Refused, Request};
use akoe_model::NativeId;
use akoe_model::diagnosis::{Refusal, StaleCause};
use akoe_net::Sender;
use akoe_rpc::{NotFoundOf, RpcError};
use akoe_store::NewestMail;
use tokio::sync::oneshot;

use crate::actor::{AccountCtx, AccountHandle};
use crate::ledger_store::LedgerDb;
use crate::log::Line;

use super::attempt;
use super::state::{Reply, Waiter};

/// What one visit to the actor left to do.
enum Visit {
    /// The request is answered, or refused.
    Done(Reply),
    /// The request waits on an attempt: its own, or one it joined.
    Wait(oneshot::Receiver<Reply>),
    /// The sender is lent out; admission runs again once it is back.
    Lent(oneshot::Receiver<()>),
    /// What the request joined was settled; admission runs again.
    Again,
    /// The mail index lacks the newest message's headers.
    Headers {
        newest: Option<NativeId>,
        sender: Option<Box<dyn Sender>>,
    },
    /// A stale refusal whose words may be read from the server.
    Words {
        refused: Refused,
        sender: Option<Box<dyn Sender>>,
    },
}

/// Admits `request` and, where it is admitted or joins, waits for its
/// outcome. The wait is the client's alone: the attempt is the actor's, and
/// finishes and is recorded whether or not anyone is still waiting.
pub(crate) async fn press(account: &AccountHandle, mut request: Request) -> Reply {
    let mut gone: Vec<NativeId> = Vec::new();
    let mut unread = false;
    loop {
        let asked = request.clone();
        match account.run(move |ctx| visit(ctx, &asked)).await? {
            Visit::Done(reply) => return reply,
            Visit::Wait(rx) => {
                return rx.await.unwrap_or_else(|_| {
                    Err(RpcError::internal(
                        "the account stopped before the outcome was recorded",
                    ))
                });
            }
            Visit::Lent(rx) => {
                let _ = rx.await;
            }
            Visit::Again => {}
            Visit::Headers { newest, sender } => {
                let read = match (newest, sender, &request.headers) {
                    (Some(id), Some(mut s), None) if !unread => {
                        s.headers_of(&id).await.ok().map(|h| (id, h))
                    }
                    _ => None,
                };
                match read {
                    Some((_, Some(headers))) => request.headers = Some(headers),
                    // In no folder: gone, so not the newest; admission runs again.
                    Some((id, None)) if !gone.contains(&id) => {
                        let marked = id.clone();
                        account.run(move |ctx| mark_gone(ctx, &marked)).await??;
                        gone.push(id);
                    }
                    // The first lookup is stale by now: admission runs again before any refusal.
                    _ if !unread => unread = true,
                    _ => {
                        Line::new("refused")
                            .account(account.name())
                            .outcome("headers-unread")
                            .info();
                        return Err(RpcError::refusal(&Refusal::HeadersUnread));
                    }
                }
            }
            Visit::Words {
                mut refused,
                sender,
            } => {
                if let (Some(id), Some(mut s)) = (refused.read_words_of.take(), sender) {
                    let words = s.words_of(&id).await;
                    put_words(&mut refused.refusal, words);
                }
                return Err(RpcError::refusal(&refused.refusal));
            }
        }
    }
}

/// One admission on the actor.
fn visit(ctx: &mut AccountCtx, request: &Request) -> Visit {
    let account = match ctx.ledger_account() {
        Ok(a) => a,
        Err(e) => return Visit::Done(Err(e)),
    };
    let side = ctx.side(None);
    let now = ctx.now();
    let admission = {
        let mut db = LedgerDb::new(&mut ctx.store, &*ctx.clock, side);
        akoe_ledger::admit(
            &mut db,
            &account,
            ctx.adapters.sender.as_deref(),
            request,
            now,
        )
    };
    let admission = match admission {
        Ok(a) => a,
        Err(e) => return Visit::Done(Err(RpcError::internal(format!("admission failed: {e}")))),
    };
    match admission {
        Admission::Answered(answer) => Visit::Done(Ok(answer)),
        Admission::Join(number) => {
            let (tx, rx) = oneshot::channel();
            match attempt::join(ctx, number, Waiter { tx, joined: true }) {
                attempt::Joined::Waiting => Visit::Wait(rx),
                attempt::Joined::Settled => Visit::Again,
                attempt::Joined::Failed(e) => Visit::Done(Err(e)),
            }
        }
        Admission::Refused(r) if r.refusal == Refusal::CannotSend && ctx.send.lent.is_some() => {
            let (tx, rx) = oneshot::channel();
            ctx.send.lent.get_or_insert_with(Vec::new).push(tx);
            Visit::Lent(rx)
        }
        Admission::Refused(refused) if refused.read_words_of.is_some() => Visit::Words {
            refused,
            sender: shared(ctx),
        },
        Admission::Refused(r) => Visit::Done(Err(RpcError::refusal(&r.refusal))),
        Admission::NoConversation(key) => {
            Visit::Done(Err(RpcError::not_found(NotFoundOf::Conversation, key)))
        }
        Admission::NeedsHeaders(key) => Visit::Headers {
            newest: newest_message(ctx, key),
            sender: shared(ctx),
        },
        Admission::Admitted { number, .. } => Visit::Wait(attempt::start(ctx, account, number)),
    }
}

/// A handle on the sender for a read off the actor; none where it cannot be
/// shared, and the read is then not made.
fn shared(ctx: &AccountCtx) -> Option<Box<dyn Sender>> {
    ctx.adapters.sender.as_ref()?.share()
}

/// The newest message of `key`'s merge set by its place, whose row the mail
/// index lacks: the one whose headers a reply answers, as admission chose it
/// (§AR-networks.4, §AR-forge.2.1).
fn newest_message(ctx: &mut AccountCtx, key: akoe_model::ConversationKey) -> Option<NativeId> {
    let copies = ctx.copies();
    let tx = ctx.store.read().ok()?;
    match crate::ledger_store::newest_mail(&tx, key, &copies).ok()? {
        Some(NewestMail::Unindexed(id)) => Some(id),
        Some(NewestMail::Headers(_)) | None => None,
    }
}

/// Marks message `id` gone from every declared folder, as a header search
/// that finished found it in none, so admission passes over it; a row the
/// index still holds of a folder the account no longer reads keeps nothing
/// from being gone (§AR-networks.4).
fn mark_gone(ctx: &mut AccountCtx, id: &NativeId) -> Result<(), RpcError> {
    let failed = |e: akoe_store::StoreError| RpcError::internal(format!("the store: {e}"));
    let folders = ctx.copies().folders;
    let tx = ctx.store.begin().map_err(failed)?;
    tx.mark_mail_gone(id, &folders.reading_order())
        .map_err(failed)?;
    tx.commit().map_err(failed)
}

/// Puts the words a read found into a stale refusal's diagnosis; without
/// them it names the message's author and time.
fn put_words(refusal: &mut Refusal, found: Option<String>) {
    if let Refusal::Stale(StaleCause::Message { words, .. }) = refusal
        && words.is_none()
    {
        *words = found.filter(|w| !w.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_words_finish_a_stale_message_and_nothing_else() {
        // §AR-store.4: the words where a read finished, else author and time.
        let cause = |words: Option<&str>| {
            Refusal::Stale(StaleCause::Message {
                author: "orders@supplier.example.org".parse().unwrap(),
                unit: None,
                at: "2026-10-13T09:00:00Z".parse().unwrap(),
                words: words.map(str::to_owned),
            })
        };
        let mut r = cause(None);
        put_words(&mut r, Some("€1,000".into()));
        assert_eq!(r, cause(Some("€1,000")));
        let mut r = cause(None);
        put_words(&mut r, None);
        assert_eq!(r, cause(None));
        let mut r = cause(None);
        put_words(&mut r, Some(String::new()));
        assert_eq!(r, cause(None));
        let mut other = Refusal::HeadersUnread;
        put_words(&mut other, Some("x".into()));
        assert_eq!(other, Refusal::HeadersUnread);
    }
}
