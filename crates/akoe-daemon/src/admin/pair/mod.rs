//! `pair`: a person pairs and activates an account at a terminal, through
//! the progress lines and answers of its own connection (§FS-privacy.1,
//! §FS-record.7, §AR-rpc.1.1).
//!
//! This build pairs a mail account by app password ([`mail`]): it asks for
//! the password without echo, checks it over verified TLS, offers the
//! folders and the two mail scopes ([`choices`]), and writes nothing until
//! the person confirms ([`write`]). Pairing by OAuth, and pairing any chat
//! network, is refused as not in this build, before anything is asked. The
//! account is paired as the files on disk declare it now, so an edit made
//! with `sudoedit` before pairing, such as a `ca_file`, counts. A pairing
//! holds no account's actor while it waits on its person: it reaches the
//! account by name for each visit, so a `reload` or `restore` meanwhile never
//! waits on the person (§AR-overview.5.1).

mod choices;
mod mail;
mod write;

use akoe_config::{Config, MailAuth};
use akoe_model::Network;
use akoe_rpc::answer_admin::{PairAnswer, PairProgress, PairReply};
use akoe_rpc::request::PairRequest;
use akoe_rpc::{NotFoundOf, RpcError};

use super::refused;
use crate::server::{Ctx, PairIo};

/// `pair`: pair and activate an account, a person's act (§FS-privacy.1,
/// §FS-record.7, §AR-rpc.1.1).
pub async fn pair(
    ctx: &Ctx,
    req: PairRequest,
    io: &mut PairIo<'_>,
) -> Result<PairAnswer, RpcError> {
    // The files as they are now: a pairing writes the account's file whole.
    let disk = Config::load(ctx.daemon.layout()).map_err(|e| {
        refused(format!(
            "the configuration is refused; fix it before pairing; nothing written:\n{e}"
        ))
    })?;
    let declared = disk
        .account(&req.account)
        .cloned()
        .ok_or_else(|| RpcError::not_found(NotFoundOf::Account, &req.account))?;
    match declared.network {
        Network::Mail => match declared.mail.as_ref().map(|m| m.auth) {
            Some(MailAuth::AppPassword) => mail::pair(ctx, &disk, declared, io).await,
            Some(MailAuth::OAuth) => Err(not_in_this_build("pairing by OAuth")),
            None => Err(refused("the account has no [mail] table; nothing written")),
        },
        other => Err(not_in_this_build(&format!(
            "pairing a {} account",
            other.as_str()
        ))),
    }
}

/// The refusal of a pairing this build cannot do.
fn not_in_this_build(what: &str) -> RpcError {
    refused(format!("{what} is not in this build; nothing written"))
}

/// Asks a question answered with text.
async fn text(io: &mut PairIo<'_>, question: String, secret: bool) -> Result<String, RpcError> {
    match io.ask(PairProgress::Prompt { question, secret }).await? {
        PairReply::Text { text } => Ok(text),
        _ => Err(off_script()),
    }
}

/// An answer of the wrong kind: the client and `akoed` disagree.
fn off_script() -> RpcError {
    refused("the answer does not fit the question; nothing written")
}
