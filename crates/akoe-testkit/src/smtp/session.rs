//! One connection to the scripted SMTP peer: greeting, `EHLO`, `STARTTLS`,
//! `AUTH`, the envelope, `DATA` and the message, with the faults around each
//! step (§AR-testing.3, §AR-networks.2).

use std::sync::Arc;

use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

use super::{Reaction, Shared, Step, Submission};
use crate::conn::{Conn, Security};
use crate::sasl;

struct Envelope {
    from: Option<String>,
    to: Vec<String>,
    /// Whether `MAIL FROM` declared `SMTPUTF8`.
    utf8: bool,
}

/// What a `MAIL FROM` or `RCPT TO` holding an address past ASCII is answered
/// without `SMTPUTF8`, as Postfix answers it (RFC 6531 section 3.4).
const UNDECLARED: &str = "553 5.6.7 Must declare SMTPUTF8 to send unicode address\r\n";

/// Serves one accepted socket until the client leaves or a fault ends it.
pub(crate) async fn serve(mut tcp: TcpStream, shared: Arc<Shared>) {
    let id = shared.open_connection();
    match shared.fault_at(Step::Connect) {
        Some(Reaction::Drop) => return,
        Some(Reaction::Delay(late)) => tokio::time::sleep(late).await,
        Some(Reaction::Hang) => {
            let mut sink = [0u8; 1024];
            while matches!(tcp.read(&mut sink).await, Ok(n) if n > 0) {}
            return;
        }
        Some(Reaction::Reply(code, text)) => {
            use tokio::io::AsyncWriteExt;
            let _ = tcp.write_all(format!("{code} {text}\r\n").as_bytes()).await;
            return;
        }
        None => {}
    }
    let security = shared.config.security;
    let Ok(mut conn) = Conn::accept(tcp, shared.acceptor.clone(), security).await else {
        return;
    };
    if conn
        .write(b"220 akoe-testkit ESMTP ready\r\n")
        .await
        .is_err()
    {
        return;
    }
    let mut authed = false;
    let mut env = Envelope {
        from: None,
        to: Vec::new(),
        utf8: false,
    };
    let offers_utf8 = shared.config.smtputf8;
    loop {
        let Ok(Some(line)) = conn.read_line().await else {
            return;
        };
        let text = String::from_utf8_lossy(&line).into_owned();
        let mut words = text.split_whitespace();
        let verb = words.next().unwrap_or_default().to_ascii_uppercase();
        let logged = if verb == "AUTH" {
            format!("AUTH {} ***", words.next().unwrap_or_default())
        } else {
            text.clone()
        };
        shared.log(id, logged);
        let step = match verb.as_str() {
            "EHLO" | "HELO" => Some(Step::Ehlo),
            "STARTTLS" => Some(Step::StartTls),
            "AUTH" => Some(Step::Auth),
            "MAIL" => Some(Step::Mail),
            "RCPT" => Some(Step::Rcpt),
            "DATA" => Some(Step::Data),
            _ => None,
        };
        match step.and_then(|s| shared.fault_at(s)) {
            Some(Reaction::Drop) => return,
            Some(Reaction::Delay(late)) => tokio::time::sleep(late).await,
            Some(Reaction::Hang) => {
                conn.hang().await;
                return;
            }
            Some(Reaction::Reply(code, t)) => {
                if conn
                    .write(format!("{code} {t}\r\n").as_bytes())
                    .await
                    .is_err()
                {
                    return;
                }
                continue;
            }
            None => {}
        }
        let secure = conn.is_tls() || security == Security::Plain;
        let reply = match verb.as_str() {
            "EHLO" | "HELO" => ehlo(security, conn.is_tls(), secure, offers_utf8),
            "STARTTLS" if security == Security::StartTls && !conn.is_tls() => {
                if conn
                    .write(b"220 2.0.0 Ready to start TLS\r\n")
                    .await
                    .is_err()
                    || conn.start_tls().await.is_err()
                {
                    return;
                }
                authed = false;
                continue;
            }
            "STARTTLS" => "502 5.5.1 STARTTLS is not offered\r\n".to_owned(),
            "AUTH" if !secure => "538 5.7.11 encryption required\r\n".to_owned(),
            "AUTH" => {
                let words: Vec<&str> = text.split_whitespace().collect();
                match auth(&shared, &mut conn, &words).await {
                    Some(true) => {
                        authed = true;
                        "235 2.7.0 Authentication successful\r\n".to_owned()
                    }
                    Some(false) => "535 5.7.8 invalid credentials\r\n".to_owned(),
                    None => return,
                }
            }
            "MAIL" if !authed => "530 5.7.0 Authentication required\r\n".to_owned(),
            "MAIL" => {
                let utf8 = declares_utf8(&text);
                if utf8 && !offers_utf8 {
                    "555 5.5.4 Unsupported option: SMTPUTF8\r\n".to_owned()
                } else if !utf8 && !path(&text).is_ascii() {
                    UNDECLARED.to_owned()
                } else {
                    env.from = Some(path(&text));
                    env.to.clear();
                    env.utf8 = utf8;
                    "250 2.1.0 OK\r\n".to_owned()
                }
            }
            "RCPT" if env.from.is_none() => "503 5.5.1 MAIL first\r\n".to_owned(),
            "RCPT" if !env.utf8 && !path(&text).is_ascii() => UNDECLARED.to_owned(),
            "RCPT" => {
                env.to.push(path(&text));
                "250 2.1.5 OK\r\n".to_owned()
            }
            "DATA" if env.to.is_empty() => "503 5.5.1 no valid recipients\r\n".to_owned(),
            "DATA" => match data(&shared, &mut conn, id, &mut env).await {
                Some(r) => r,
                None => return,
            },
            "RSET" => {
                env.from = None;
                env.to.clear();
                env.utf8 = false;
                "250 2.0.0 OK\r\n".to_owned()
            }
            "NOOP" => "250 2.0.0 OK\r\n".to_owned(),
            "QUIT" => {
                let _ = conn.write(b"221 2.0.0 Bye\r\n").await;
                return;
            }
            _ => "502 5.5.2 command not recognized\r\n".to_owned(),
        };
        if conn.write(reply.as_bytes()).await.is_err() {
            return;
        }
    }
}

fn ehlo(security: Security, tls: bool, secure: bool, utf8: bool) -> String {
    let mut lines = vec!["akoe-testkit", "8BITMIME"];
    if utf8 {
        lines.push("SMTPUTF8");
    }
    if security == Security::StartTls && !tls {
        lines.push("STARTTLS");
    }
    if secure {
        lines.push("AUTH PLAIN LOGIN XOAUTH2");
    }
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        let sep = if i + 1 == lines.len() { ' ' } else { '-' };
        out.push_str(&format!("250{sep}{l}\r\n"));
    }
    out
}

/// Whether a `MAIL FROM` line carries the `SMTPUTF8` parameter after its path.
fn declares_utf8(line: &str) -> bool {
    let after = line.rfind('>').map_or("", |p| &line[p + 1..]);
    after
        .split_whitespace()
        .any(|w| w.eq_ignore_ascii_case("SMTPUTF8"))
}

/// The address inside `<…>` of a `MAIL FROM` or `RCPT TO` line.
fn path(line: &str) -> String {
    let start = line.find('<').map_or(0, |p| p + 1);
    let end = line[start..].find('>').map_or(line.len(), |p| start + p);
    line[start..end].to_owned()
}

/// Runs a SASL exchange; `None` if the connection ended.
async fn auth(shared: &Shared, conn: &mut Conn, words: &[&str]) -> Option<bool> {
    let mechanism = words
        .get(1)
        .copied()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let c = &shared.config;
    match mechanism.as_str() {
        "LOGIN" => {
            let user = sasl::decode(&ask(conn, "VXNlcm5hbWU6").await?);
            let pass = sasl::decode(&ask(conn, "UGFzc3dvcmQ6").await?);
            Some(
                user.as_deref() == Some(c.user.as_bytes())
                    && pass.as_deref() == Some(c.secret.as_bytes()),
            )
        }
        "PLAIN" | "XOAUTH2" => {
            let response = match words.get(2) {
                Some(initial) => initial.as_bytes().to_vec(),
                None => ask(conn, "").await?,
            };
            Some(
                sasl::decode(&response)
                    .is_some_and(|r| sasl::proves(&mechanism, &r, &c.user, &c.secret)),
            )
        }
        _ => Some(false),
    }
}

/// Sends a `334` challenge and reads the client's response line.
async fn ask(conn: &mut Conn, prompt: &str) -> Option<Vec<u8>> {
    conn.write(format!("334 {prompt}\r\n").as_bytes())
        .await
        .ok()?;
    conn.read_line().await.ok()?
}

/// Answers `DATA`, reads the message to its final `.`, records it, and
/// returns the reply to the message; `None` if the connection ends.
async fn data(shared: &Shared, conn: &mut Conn, id: u64, env: &mut Envelope) -> Option<String> {
    conn.write(b"354 End data with <CR><LF>.<CR><LF>\r\n")
        .await
        .ok()?;
    let mut body = Vec::new();
    loop {
        let line = conn.read_line().await.ok()??;
        if line == b"." {
            break;
        }
        body.extend_from_slice(line.strip_prefix(b".").unwrap_or(&line));
        body.extend_from_slice(b"\r\n");
    }
    let index = {
        let mut s = shared.state();
        s.submissions.push(Submission {
            connection: id,
            mail_from: env.from.take().unwrap_or_default(),
            rcpt_to: std::mem::take(&mut env.to),
            data: body,
            accepted: false,
        });
        s.submissions.len() - 1
    };
    let reaction = match shared.fault_at(Step::Message) {
        Some(Reaction::Delay(late)) => {
            tokio::time::sleep(late).await;
            None
        }
        other => other,
    };
    match reaction {
        Some(Reaction::Drop) => None,
        Some(Reaction::Hang) => {
            conn.hang().await;
            None
        }
        Some(Reaction::Reply(code, t)) => Some(format!("{code} {t}\r\n")),
        Some(Reaction::Delay(_)) | None => {
            shared.state().submissions[index].accepted = true;
            Some(format!("250 2.0.0 OK queued as {id}.{index}\r\n"))
        }
    }
}
