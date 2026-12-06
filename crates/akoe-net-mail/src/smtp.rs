//! The one SMTP attempt of an operation's frozen bytes, with no retry of
//! Akoe's or lettre's, and its classification (§AR-networks.2,
//! §AR-networks.4, §FS-sending.2).
//!
//! Anything that fails before the message's final dot is `Rejected`: the
//! server cannot have taken a message whose end it never saw, so nothing was
//! sent. A negative reply to the final dot is `Rejected` too. Anything else
//! after the message began, a dropped connection or a timeout with no reply,
//! is `Unknown`: the server may have queued it. The envelope is read from the
//! frozen bytes, so the attempt submits exactly what admission froze, with
//! the reader's own reading of an address
//! ([`crate::address::addr_specs`]), and a recipient the headers name that
//! cannot be an envelope recipient rejects the attempt before `MAIL FROM`
//! rather than leave that person out unseen. A domain past ASCII is written
//! in IDNA's form, so only a local part past ASCII needs `SMTPUTF8`, and a
//! message id past it in `In-Reply-To` or `References`, which has no ASCII
//! form either (§AR-networks.4.1).

use std::future::Future;
use std::time::Duration;

use lettre::Address;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::AsyncSmtpConnection;
use lettre::transport::smtp::commands::{Data, Mail, Rcpt};
use lettre::transport::smtp::extension::{ClientId, Extension, MailParameter};
use mail_parser::MessageParser;

use akoe_net::send::{Attempt, Frozen};

use crate::address::addr_specs;
use crate::render::ascii_domain;
use crate::settings::{MailSettings, Secret, Security};
use crate::tls;

fn rejected(why: &str) -> Attempt {
    Attempt::Rejected {
        why: why.to_owned(),
    }
}

const NO_ENVELOPE: &str = "the frozen message names no sender or recipient";

/// Whether the frozen headers name a message id past ASCII, as a reply to
/// a mail whose `Message-ID` is 8-bit does (§AR-networks.4.1).
fn ids_past_ascii(bytes: &[u8]) -> bool {
    let Some(m) = MessageParser::default().parse_headers(bytes) else {
        return false;
    };
    ["In-Reply-To", "References"]
        .iter()
        .any(|f| m.header_raw(*f).is_some_and(|v| !v.is_ascii()))
}

/// An addr-spec as the envelope writes it: its domain in ASCII, a domain
/// past it in IDNA's form (§AR-networks.4.1).
fn envelope_address(spec: &str) -> Option<Address> {
    let (local, domain) = spec.rsplit_once('@')?;
    format!("{local}@{}", ascii_domain(domain)?).parse().ok()
}

/// The envelope the frozen bytes name: `From`, then `To`, `Cc` and `Bcc`;
/// an error where any of them cannot be an envelope address.
pub(crate) fn envelope(bytes: &[u8]) -> Result<(Address, Vec<Address>), &'static str> {
    let m = MessageParser::default().parse(bytes).ok_or(NO_ENVELOPE)?;
    let from = addr_specs(m.from(), m.header_raw("From"));
    let from = from.first().and_then(|a| envelope_address(a));
    let from = from.ok_or(NO_ENVELOPE)?;
    let mut rcpt: Vec<Address> = Vec::new();
    for field in ["To", "Cc", "Bcc"] {
        let list = m.header(field).and_then(|v| v.as_address());
        for spec in addr_specs(list, m.header_raw(field)) {
            let a = envelope_address(&spec)
                .ok_or("a recipient of the frozen message cannot be addressed")?;
            if !rcpt.contains(&a) {
                rcpt.push(a);
            }
        }
    }
    if rcpt.is_empty() {
        return Err(NO_ENVELOPE);
    }
    Ok((from, rcpt))
}

/// A step before the message: failing or timing out is `Rejected`.
async fn before<T, E, F>(t: Duration, f: F, why: &str) -> Result<T, Attempt>
where
    F: Future<Output = Result<T, E>>,
{
    match tokio::time::timeout(t, f).await {
        Ok(Ok(v)) => Ok(v),
        _ => Err(rejected(why)),
    }
}

/// Ends a session before the message: its `QUIT` is a step too, so a server
/// that never answers it holds the attempt no longer than one step
/// (§AR-networks.4.1).
async fn abort(t: Duration, conn: &mut AsyncSmtpConnection) {
    let _ = tokio::time::timeout(t, conn.abort()).await;
}

async fn connect(s: &MailSettings, id: &ClientId) -> Result<AsyncSmtpConnection, Attempt> {
    let host = s.smtp.host.as_str();
    let params = tls::smtp_parameters(&s.trust, host)
        .map_err(|_| rejected("the trusted roots are unusable"))?;
    let t = s.timeout;
    let addr = (host, s.smtp.port);
    match s.smtp.security {
        Security::Implicit => {
            let conn = AsyncSmtpConnection::connect_tokio1(addr, Some(t), id, Some(params), None);
            before(t, conn, "no verified TLS connection to the SMTP server").await
        }
        Security::StartTls => {
            let conn = AsyncSmtpConnection::connect_tokio1(addr, Some(t), id, None, None);
            let mut conn = before(t, conn, "the SMTP server did not answer").await?;
            if !conn.can_starttls() {
                abort(t, &mut conn).await;
                return Err(rejected("the SMTP server offers no STARTTLS"));
            }
            before(
                t,
                conn.starttls(params, id),
                "STARTTLS with the SMTP server failed",
            )
            .await?;
            Ok(conn)
        }
    }
}

async fn submit(s: &MailSettings, frozen: &Frozen) -> Result<(), Attempt> {
    let (from, rcpt) = envelope(&frozen.bytes).map_err(rejected)?;
    let id = ClientId::Domain(s.hello_name.clone());
    let t = s.timeout;
    let mut conn = connect(s, &id).await?;
    if !conn.is_encrypted() {
        abort(t, &mut conn).await;
        return Err(rejected("the SMTP connection is not encrypted"));
    }
    // Only a local part past ASCII is left once each domain is in IDNA's form (RFC 6531).
    let address = std::iter::once(&from)
        .chain(&rcpt)
        .any(|a| !a.user().is_ascii());
    let id = ids_past_ascii(&frozen.bytes);
    if (address || id) && !conn.server_info().supports_feature(Extension::SmtpUtfEight) {
        abort(t, &mut conn).await;
        return Err(rejected(if address {
            "the SMTP server offers no SMTPUTF8 for an address past ASCII"
        } else {
            "the SMTP server offers no SMTPUTF8 for a message id past ASCII"
        }));
    }
    let parameters = if address || id {
        vec![MailParameter::SmtpUtfEight]
    } else {
        vec![]
    };
    let user = s.login.user.clone();
    let (mechanisms, secret) = match &s.login.secret {
        Secret::AppPassword(p) => (vec![Mechanism::Plain, Mechanism::Login], p.clone()),
        Secret::OAuth(token) => (vec![Mechanism::Xoauth2], token.clone()),
    };
    let creds = Credentials::new(user, secret);
    before(
        t,
        conn.auth(&mechanisms, &creds),
        "the SMTP server refused the login",
    )
    .await?;
    before(
        t,
        conn.command(Mail::new(Some(from), parameters)),
        "the SMTP server refused the sender",
    )
    .await?;
    for r in rcpt {
        let step = conn.command(Rcpt::new(r, vec![]));
        before(t, step, "the SMTP server refused a recipient").await?;
    }
    before(t, conn.command(Data), "the SMTP server refused DATA").await?;
    match tokio::time::timeout(t, conn.message(&frozen.bytes)).await {
        Ok(Ok(_)) => {
            let _ = tokio::time::timeout(t, conn.quit()).await;
            Ok(())
        }
        Ok(Err(e)) if e.is_permanent() || e.is_transient() => {
            Err(rejected("the SMTP server refused the message"))
        }
        Ok(Err(_)) => Err(Attempt::Unknown {
            why: "the connection ended after the message was sent".to_owned(),
        }),
        Err(_) => Err(Attempt::Unknown {
            why: "no reply came to the message's final dot".to_owned(),
        }),
    }
}

/// Makes the one submission of `frozen` (§AR-networks.2).
pub(crate) async fn attempt(s: &MailSettings, frozen: &Frozen) -> Attempt {
    match submit(s, frozen).await {
        Ok(()) => Attempt::Accepted { network_id: None },
        Err(a) => a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_envelope_comes_from_the_frozen_headers() {
        let raw = b"From: owner@example.org\r\nTo: Bo <bo@example.org>\r\n\
            Cc: cy@example.org, bo@example.org\r\nSubject: x\r\n\r\nhi\r\n";
        let (from, rcpt) = envelope(raw).unwrap();
        assert_eq!(from.to_string(), "owner@example.org");
        let rcpt: Vec<String> = rcpt.iter().map(ToString::to_string).collect();
        assert_eq!(rcpt, vec!["bo@example.org", "cy@example.org"]);
        let none = envelope(b"From: owner@example.org\r\n\r\nhi\r\n");
        assert_eq!(none.unwrap_err(), NO_ENVELOPE);
    }
}
