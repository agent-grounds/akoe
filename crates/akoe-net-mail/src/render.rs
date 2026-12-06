//! Rendering an admitted operation into the exact bytes the one attempt
//! submits, with the `Message-ID` assigned before submission
//! (§AR-networks.4, §AR-ledger.2 step 8, §FS-sending.11).
//!
//! A reply is addressed, given its subject and threaded by [`crate::reply`].
//! Akoe sets `From`, `Date` and `Message-ID`, the last 7-bit whatever the
//! address's domain (§AR-networks.4.1). Rendering is synchronous and touches
//! no network.

use std::time::SystemTime;

use lettre::Message;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use sha2::{Digest, Sha256};

use akoe_model::NativeId;
use akoe_model::diagnosis::Refusal;
use akoe_model::mail::MailHeaders;
use akoe_model::payload::Payload;
use akoe_net::send::{Admitted, Frozen, ReplyContext};

use crate::imap::quote;
use crate::reply::{re, reply_all, threading_headers};
use crate::settings::MailSettings;

pub(crate) fn unrenderable(what: &str) -> Refusal {
    Refusal::Unrenderable(what.to_owned())
}

/// A domain in ASCII, one past it in IDNA's form, as a `Message-ID` and the
/// SMTP envelope write it: so every id Akoe issues is one its own follow-ups
/// and header fetch can search for, and no server needs `SMTPUTF8` for a
/// domain (§AR-networks.4.1). `None` where IDNA cannot write it.
pub(crate) fn ascii_domain(domain: &str) -> Option<String> {
    if domain.is_ascii() {
        return Some(domain.to_owned());
    }
    idna::domain_to_ascii(domain).ok()
}

fn id_domain(domain: &str) -> Result<String, Refusal> {
    ascii_domain(domain).ok_or_else(|| unrenderable("the from address's domain"))
}

/// The `Message-ID` of operation `number`, unique however the ledger was
/// rebuilt, in the from address's domain.
fn message_id(op: &Admitted, domain: &str, now: SystemTime, body: &str) -> String {
    let nanos = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut h = Sha256::new();
    h.update(op.number.get().to_be_bytes());
    h.update(op.from.as_str().as_bytes());
    h.update(nanos.to_be_bytes());
    h.update(body.as_bytes());
    let hex: String = h.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("<akoe.{}.{hex}@{domain}>", op.number.get())
}

pub(crate) fn mailbox(a: &str) -> Result<Mailbox, Refusal> {
    a.parse()
        .map_err(|_| unrenderable("an address does not parse"))
}

/// What one rendering writes.
struct Draft<'a> {
    to: Vec<String>,
    cc: Vec<String>,
    subject: String,
    body: &'a str,
    parent: Option<&'a MailHeaders>,
}

fn draft<'a>(op: &'a Admitted, owner: &[String]) -> Result<Draft<'a>, Refusal> {
    let headers = match &op.context {
        Some(ReplyContext::Mail(h)) => Some(h),
        Some(ReplyContext::Chat { .. }) => return Err(unrenderable("a chat context on mail")),
        None => None,
    };
    let reply = |body: &'a str| {
        let h = headers.ok_or(Refusal::HeadersUnread)?;
        let (to, cc) = reply_all(h, owner)?;
        Ok(Draft {
            to,
            cc,
            subject: re(h.subject.as_deref()),
            body,
            parent: Some(h),
        })
    };
    match &op.payload {
        Payload::Reply { text } => reply(text),
        Payload::Send(s) if s.reply_to.is_some() => reply(&s.body),
        Payload::Send(s) => Ok(Draft {
            to: s.to.clone(),
            cc: s.cc.clone(),
            subject: s.subject.clone().unwrap_or_default(),
            body: &s.body,
            parent: None,
        }),
    }
}

/// Renders `op` into frozen bytes and its `Message-ID` (§AR-networks.4).
pub(crate) fn render(_settings: &MailSettings, op: &Admitted) -> Result<Frozen, Refusal> {
    if let Payload::Send(s) = &op.payload
        && let Some(l) = s.label.as_deref()
    {
        if l.is_empty() {
            // An empty label names no room, so its Record could not note it (§AR-networks.4.1).
            return Err(unrenderable("the label is empty"));
        }
        if quote(l).is_none() {
            // A label is written into an IMAP command line on Gmail (§AR-networks.4.1).
            return Err(unrenderable("the label holds a control character"));
        }
    }
    let owner: Vec<String> = op.owner.iter().map(|p| p.as_str().to_owned()).collect();
    let d = draft(op, &owner)?;
    if d.to.is_empty() && d.cc.is_empty() {
        return Err(unrenderable("the message has no recipient"));
    }
    let from = mailbox(op.from.as_str())?;
    let domain = id_domain(from.email.domain())?;
    let now = SystemTime::now();
    let id = message_id(op, &domain, now, d.body);
    let mut b = Message::builder()
        .from(from)
        .date(now)
        .message_id(Some(id.clone()))
        .subject(d.subject)
        .header(ContentType::TEXT_PLAIN);
    for a in &d.to {
        b = b.to(mailbox(a)?);
    }
    for a in &d.cc {
        b = b.cc(mailbox(a)?);
    }
    for header in d.parent.map(threading_headers).unwrap_or_default() {
        b = b.raw_header(header);
    }
    let message = b
        .body(d.body.to_owned())
        .map_err(|_| unrenderable("the message does not build"))?;
    let native_id: NativeId = id
        .parse()
        .map_err(|_| unrenderable("the message id is invalid"))?;
    Ok(Frozen {
        bytes: message.formatted(),
        native_id: Some(native_id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_id_writes_its_domain_in_ascii() {
        // §AR-networks.4.1: an id past 7-bit is never searched for, so Akoe issues none.
        assert_eq!(
            id_domain("müller.example.org").unwrap(),
            "xn--mller-kva.example.org"
        );
        assert_eq!(id_domain("Example.org").unwrap(), "Example.org");
    }
}
