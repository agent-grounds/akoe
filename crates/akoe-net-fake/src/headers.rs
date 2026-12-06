//! A mailbox message's headers and words, as the fake sender reads them for a
//! mail reply whose newest message the mail index lacks, and for a stale
//! refusal's words (§AR-networks.4).
//!
//! The fake keeps no mail index, so a reply on a fake mail account always
//! asks for them. They are read from the mailbox's newest copy of the message,
//! as the server holds it now: its `Message-ID`, author and recipients, and
//! the earlier messages of its conversation as its `References`, the last of
//! them its `In-Reply-To`. The fake carries no subject.

use akoe_model::NativeId;
use akoe_model::mail::MailHeaders;
use akoe_model::message::ObservedMessage;
use akoe_net::observation::{ObservedConversation, ReadFailure};

/// The headers of message `id` in `mailbox`; a message no conversation holds
/// is a read that did not finish, as at a server that no longer has it.
pub(crate) fn of(
    mailbox: &[ObservedConversation],
    id: &NativeId,
) -> Result<MailHeaders, ReadFailure> {
    let Some((messages, at)) = standing(mailbox, id) else {
        return Err(ReadFailure::incomplete("a read of mail headers"));
    };
    let message = &messages[at];
    let earlier: Vec<NativeId> = messages[..at].iter().map(|m| m.native_id.clone()).collect();
    let lower = |v: &[String]| v.iter().map(|a| a.to_lowercase()).collect::<Vec<_>>();
    let (to, cc) = message
        .recipients
        .as_ref()
        .map_or((vec![], vec![]), |r| (lower(&r.to), lower(&r.cc)));
    Ok(MailHeaders {
        message_id: Some(id.clone()),
        in_reply_to: earlier.last().cloned().into_iter().collect(),
        references: earlier,
        from: vec![message.author.as_str().to_lowercase()],
        to,
        cc,
        ..MailHeaders::default()
    })
}

/// The words of message `id` in `mailbox`, as a fetch of its body reads them;
/// none for a message the server no longer has.
pub(crate) fn words_of(mailbox: &[ObservedConversation], id: &NativeId) -> Option<String> {
    let (messages, at) = standing(mailbox, id)?;
    messages[at].words.clone()
}

/// The conversation holding the mailbox's newest copy of message `id`, and
/// where in it the copy stands.
fn standing<'m>(
    mailbox: &'m [ObservedConversation],
    id: &NativeId,
) -> Option<(&'m [ObservedMessage], usize)> {
    mailbox.iter().rev().find_map(|c| {
        let at = c.messages.iter().rposition(|m| &m.native_id == id)?;
        Some((c.messages.as_slice(), at))
    })
}
