//! Rendering an admitted operation into the exact bytes the one attempt
//! submits, with the `Message-ID` assigned before submission
//! (§AR-networks.4, §AR-ledger.2 step 8, §FS-sending.11).
//!
//! A reply goes Reply All: to the newest message's `Reply-To`, or its `From`,
//! and every other recipient of it, less the owner's identities; it carries
//! that message's subject prefixed `Re: ` once and the `In-Reply-To` and
//! `References` that keep it in the thread (§FS-names.2). Akoe sets `From`,
//! `Date` and `Message-ID`, the last 7-bit whatever the address's domain
//! (§AR-networks.4.1). Rendering is synchronous and touches no network.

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

use crate::headers::searchable;
use crate::imap::quote;
use crate::settings::MailSettings;

fn unrenderable(what: &str) -> Refusal {
    Refusal::Unrenderable(what.to_owned())
}

/// The newest message's subject, prefixed `Re: ` once.
pub(crate) fn re(subject: Option<&str>) -> String {
    let s = subject.unwrap_or("").trim();
    // Bytes, not a str slice: byte 3 may fall inside a character.
    let already = s
        .as_bytes()
        .get(..3)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"re:"));
    if already {
        s.to_owned()
    } else {
        format!("Re: {s}")
    }
}

fn push_unique(out: &mut Vec<String>, a: &str, skip: &[String]) {
    let a = a.to_lowercase();
    if !out.contains(&a) && !skip.contains(&a) {
        out.push(a);
    }
}

/// Reply All's recipients: `(to, cc)`, less the owner's identities. Where
/// the newest message is the owner's own, it goes to that message's
/// recipients, as a mail client answers its own message. A recipient other
/// than the sender that no mail can be addressed to, such as a local-only
/// `sales` or a domain with an empty label, is left out, as a mail client
/// leaves it, rather than refuse every reply in the thread. A sender that
/// cannot be addressed, or none at all, as a `(no-from)` mail has, leaves no
/// one to answer and refuses the reply (§FS-sending.11.1, §FS-names.4.4.1).
pub(crate) fn reply_all(
    h: &MailHeaders,
    owner: &[String],
) -> Result<(Vec<String>, Vec<String>), Refusal> {
    let no_sender = || unrenderable("the sender's address does not parse");
    let owner: Vec<String> = owner.iter().map(|o| o.to_lowercase()).collect();
    let sender = if h.reply_to.is_empty() {
        &h.from
    } else {
        &h.reply_to
    };
    let mut to = Vec::new();
    for a in sender {
        push_unique(&mut to, a, &owner);
    }
    // A message no one sent is no message of the owner's (§FS-names.4.4.1).
    if sender.is_empty() || to.iter().any(|a| mailbox(a).is_err()) {
        return Err(no_sender());
    }
    let others = |a: &&String| mailbox(a).is_ok();
    let mut cc = Vec::new();
    if to.is_empty() {
        for a in h.to.iter().filter(others) {
            push_unique(&mut to, a, &owner);
        }
        for a in h.cc.iter().filter(others) {
            push_unique(&mut cc, a, &[owner.clone(), to.clone()].concat());
        }
    } else {
        for a in h.to.iter().chain(&h.cc).filter(others) {
            push_unique(&mut cc, a, &[owner.clone(), to.clone()].concat());
        }
    }
    Ok((to, cc))
}

/// The `References` of a reply: the newest message's, then its id, less any
/// digest Akoe made, since no other client knows it, and any 8-bit id, which
/// lettre would write as an RFC 2047 encoded word that no reader takes for an
/// id (§AR-networks.4.1).
fn references(h: &MailHeaders) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let parent = h.message_id.iter();
    let ids = if h.references.is_empty() {
        h.in_reply_to.iter().chain(parent)
    } else {
        h.references.iter().chain(parent)
    };
    for id in ids.filter(|id| searchable(id)) {
        if !out.iter().any(|o| o == id.as_str()) {
            out.push(id.as_str().to_owned());
        }
    }
    out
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

fn mailbox(a: &str) -> Result<Mailbox, Refusal> {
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
    if let Some(h) = d.parent {
        if let Some(parent) = h.message_id.as_ref().filter(|id| searchable(id)) {
            b = b.in_reply_to(parent.as_str().to_owned());
        }
        let refs = references(h);
        if !refs.is_empty() {
            b = b.references(refs.join(" "));
        }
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

    fn headers() -> MailHeaders {
        MailHeaders {
            message_id: Some("<o12@supplier.example.org>".parse().unwrap()),
            references: vec!["<a0@example.org>".parse().unwrap()],
            in_reply_to: vec![],
            subject: Some("Order 12".into()),
            from: vec!["orders@supplier.example.org".into()],
            reply_to: vec![],
            to: vec![
                "owner@example.org".into(),
                "sales@supplier.example.org".into(),
            ],
            cc: vec![],
        }
    }

    #[test]
    fn reply_all_answers_the_sender_and_copies_the_rest() {
        // §FS-sending.11's example: to orders@, cc sales@, never the owner.
        let owner = ["owner@example.org".to_owned()];
        let (to, cc) = reply_all(&headers(), &owner).unwrap();
        assert_eq!(to, vec!["orders@supplier.example.org"]);
        assert_eq!(cc, vec!["sales@supplier.example.org"]);
        let mut h = headers();
        h.from = vec!["noreply@supplier.example.org".into()];
        h.reply_to = vec!["sales@supplier.example.org".into()];
        let (to, cc) = reply_all(&h, &owner).unwrap();
        assert_eq!(to, vec!["sales@supplier.example.org"]);
        assert!(cc.is_empty());
        let mut own = headers();
        own.from = owner.to_vec();
        own.to = vec!["ana@example.org".into()];
        own.cc = vec!["bo@example.org".into()];
        assert_eq!(
            reply_all(&own, &owner),
            Ok((
                vec!["ana@example.org".into()],
                vec!["bo@example.org".into()]
            ))
        );
    }

    #[test]
    fn a_reply_to_a_mail_with_no_sender_address_is_refused() {
        // §FS-names.4.4.1: a `(no-from)` mail names no one, so it is not the owner's own and
        // there is no one to answer (§FS-sending.11.1); its Cc alone never gets the reply.
        let owner = ["owner@example.org".to_owned()];
        let mut desk = headers();
        desk.from = vec![];
        desk.cc = vec!["bo@example.com".into()];
        let refused = Err(unrenderable("the sender's address does not parse"));
        assert_eq!(reply_all(&desk, &owner), refused);
        desk.reply_to = vec!["sales".into()];
        assert_eq!(reply_all(&desk, &owner), refused);
        desk.reply_to = vec!["orders@supplier.example.org".into()];
        assert!(reply_all(&desk, &owner).is_ok());
    }

    #[test]
    fn a_subject_whose_third_byte_is_inside_a_character_gets_re_once() {
        // §AR-networks.4: the reply takes the newest message's decoded Subject,
        // so any UTF-8 reaches `re` (§FS-sending.11).
        for s in [
            "Привет",
            "Grüße aus Berlin",
            "Ελληνικά",
            "1€ offer",
            "🎉 Party",
            "שלום",
            "مرحبا",
        ] {
            assert_eq!(re(Some(s)), format!("Re: {s}"));
        }
        assert_eq!(re(Some("re:Привет")), "re:Привет");
        assert_eq!(re(Some("Ré")), "Re: Ré");
        assert_eq!(re(Some("ü")), "Re: ü");
    }

    #[test]
    fn a_message_id_writes_its_domain_in_ascii() {
        // §AR-networks.4.1: an id past 7-bit is never searched for, so Akoe issues none.
        assert_eq!(
            id_domain("müller.example.org").unwrap(),
            "xn--mller-kva.example.org"
        );
        assert_eq!(id_domain("Example.org").unwrap(), "Example.org");
    }

    #[test]
    fn the_subject_gets_re_once_and_references_end_with_the_parent() {
        assert_eq!(re(Some("Order 12")), "Re: Order 12");
        assert_eq!(re(Some("RE: Order 12")), "RE: Order 12");
        assert_eq!(
            references(&headers()),
            vec!["<a0@example.org>", "<o12@supplier.example.org>"]
        );
    }
}
