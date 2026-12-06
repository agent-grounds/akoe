//! A mailbox message's headers, as the fake sender reads them for a mail
//! reply whose newest message the mail index lacks (§AR-networks.4).
//!
//! The fake keeps no mail index, so a reply on a fake mail account always
//! asks for them. They are built from the message as the mailbox reports it:
//! its `Message-ID`, author and recipients, and the earlier messages of its
//! conversation as its `References`, the last of them its `In-Reply-To`.

use akoe_model::NativeId;
use akoe_model::mail::MailHeaders;
use akoe_net::observation::{ObservedConversation, ReadFailure};

/// The headers of message `id` in `mailbox`; a message no conversation holds
/// is a read that did not finish, as at a server that no longer has it.
pub(crate) fn of(
    mailbox: &[ObservedConversation],
    id: &NativeId,
) -> Result<MailHeaders, ReadFailure> {
    for conversation in mailbox {
        let messages = &conversation.messages;
        let Some(at) = messages.iter().position(|m| &m.native_id == id) else {
            continue;
        };
        let message = &messages[at];
        let earlier: Vec<NativeId> = messages[..at].iter().map(|m| m.native_id.clone()).collect();
        let lower = |v: &[String]| v.iter().map(|a| a.to_lowercase()).collect::<Vec<_>>();
        let (to, cc) = message
            .recipients
            .as_ref()
            .map_or((vec![], vec![]), |r| (lower(&r.to), lower(&r.cc)));
        return Ok(MailHeaders {
            message_id: Some(id.clone()),
            in_reply_to: earlier.last().cloned().into_iter().collect(),
            references: earlier,
            from: vec![message.author.as_str().to_lowercase()],
            to,
            cc,
            ..MailHeaders::default()
        });
    }
    Err(ReadFailure::incomplete("a read of mail headers"))
}
