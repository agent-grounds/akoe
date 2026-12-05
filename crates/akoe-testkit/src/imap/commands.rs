//! The scripted IMAP peer's commands outside a selected folder: capabilities,
//! TLS, authentication, `LIST`, `SELECT`, `EXAMINE` and `APPEND`
//! (§AR-testing.3, §FS-privacy.1).
//!
//! In `STARTTLS` mode the peer refuses credentials until TLS is up, as a
//! server that advertises `LOGINDISABLED` does.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::OffsetDateTime;

use super::search::date;
use super::selected;
use super::{Shared, same_folder};
use crate::conn::{Conn, Security};
use crate::proto::Arg;
use crate::sasl;

/// What the connection does after the reply is written.
pub(crate) enum After {
    Nothing,
    StartTls,
    Close,
}

/// The bytes of a reply, and what follows it.
pub(crate) struct Reply {
    pub(crate) bytes: Vec<u8>,
    pub(crate) after: After,
}

impl Reply {
    pub(crate) fn new(text: String) -> Self {
        Self {
            bytes: text.into_bytes(),
            after: After::Nothing,
        }
    }

    pub(crate) fn tagged(tag: &str, status: &str, text: &str) -> Self {
        Self::new(format!("{tag} {status} {text}\r\n"))
    }
}

/// A folder opened on the connection.
pub(crate) struct Selected {
    pub(crate) folder: String,
    pub(crate) read_only: bool,
}

/// One connection's state.
pub(crate) struct Session {
    pub(crate) shared: Arc<Shared>,
    authed: bool,
    tls: bool,
    pub(crate) selected: Option<Selected>,
}

impl Session {
    pub(crate) fn new(shared: Arc<Shared>) -> Self {
        let tls = shared.config.security == Security::Implicit;
        Self {
            shared,
            authed: false,
            tls,
            selected: None,
        }
    }

    fn credentials_allowed(&self) -> bool {
        self.tls || self.shared.config.security == Security::Plain
    }

    fn capabilities(&self) -> String {
        let c = &self.shared.config;
        let mut caps = vec!["IMAP4rev1", "UIDPLUS"];
        if c.security == Security::StartTls && !self.tls {
            caps.extend(["STARTTLS", "LOGINDISABLED"]);
        } else {
            caps.extend(["AUTH=PLAIN", "AUTH=XOAUTH2"]);
        }
        if c.offers_move {
            caps.push("MOVE");
        }
        if c.gmail {
            caps.push("X-GM-EXT-1");
        }
        caps.join(" ")
    }

    /// Carries out one command and returns its reply.
    pub(crate) async fn execute(&mut self, tag: &str, args: &[Arg], conn: &mut Conn) -> Reply {
        let verb = args.first().map(Arg::upper).unwrap_or_default();
        let rest = args.get(1..).unwrap_or(&[]);
        match verb.as_str() {
            "CAPABILITY" => Reply::new(format!(
                "* CAPABILITY {}\r\n{tag} OK CAPABILITY completed\r\n",
                self.capabilities()
            )),
            "NOOP" => Reply::tagged(tag, "OK", "NOOP completed"),
            "LOGOUT" => Reply {
                bytes: format!("* BYE logging out\r\n{tag} OK LOGOUT completed\r\n").into_bytes(),
                after: After::Close,
            },
            "STARTTLS" if self.shared.config.security == Security::StartTls && !self.tls => {
                self.tls = true;
                Reply {
                    bytes: format!("{tag} OK Begin TLS negotiation now\r\n").into_bytes(),
                    after: After::StartTls,
                }
            }
            "STARTTLS" => Reply::tagged(tag, "BAD", "STARTTLS is not offered"),
            "LOGIN" => self.login(tag, rest),
            "AUTHENTICATE" => self.authenticate(tag, rest, conn).await,
            _ if !self.authed => Reply::tagged(tag, "NO", "not authenticated"),
            "LIST" | "LSUB" => self.list(tag),
            "SELECT" | "EXAMINE" => self.open(tag, rest, verb == "EXAMINE"),
            "APPEND" => self.append(tag, rest),
            "UID" => {
                let sub = rest.first().map(Arg::upper).unwrap_or_default();
                selected::execute(self, tag, &sub, rest.get(1..).unwrap_or(&[]), true)
            }
            _ => selected::execute(self, tag, &verb, rest, false),
        }
    }

    fn login(&mut self, tag: &str, args: &[Arg]) -> Reply {
        if !self.credentials_allowed() {
            return Reply::tagged(tag, "NO", "LOGINDISABLED until STARTTLS");
        }
        let c = &self.shared.config;
        let user = args.first().and_then(Arg::text);
        let pass = args.get(1).and_then(Arg::text);
        if user.as_deref() == Some(c.user.as_str()) && pass.as_deref() == Some(c.secret.as_str()) {
            self.authed = true;
            Reply::tagged(tag, "OK", "LOGIN completed")
        } else {
            Reply::tagged(tag, "NO", "[AUTHENTICATIONFAILED] invalid credentials")
        }
    }

    async fn authenticate(&mut self, tag: &str, args: &[Arg], conn: &mut Conn) -> Reply {
        if !self.credentials_allowed() {
            return Reply::tagged(tag, "NO", "LOGINDISABLED until STARTTLS");
        }
        let mechanism = args.first().map(Arg::upper).unwrap_or_default();
        if conn.write(b"+ \r\n").await.is_err() {
            return Reply::new(String::new());
        }
        let Ok(Some(line)) = conn.read_line().await else {
            return Reply::new(String::new());
        };
        if line == b"*" {
            return Reply::tagged(tag, "BAD", "AUTHENTICATE cancelled");
        }
        let c = &self.shared.config;
        let proved =
            sasl::decode(&line).is_some_and(|r| sasl::proves(&mechanism, &r, &c.user, &c.secret));
        if proved {
            self.authed = true;
            Reply::tagged(tag, "OK", "AUTHENTICATE completed")
        } else {
            Reply::tagged(tag, "NO", "[AUTHENTICATIONFAILED] invalid credentials")
        }
    }

    fn list(&self, tag: &str) -> Reply {
        let mut out = String::new();
        for f in &self.shared.state().folders {
            out.push_str(&format!(
                "* LIST (\\HasNoChildren) \"/\" \"{}\"\r\n",
                f.name
            ));
        }
        out.push_str(&format!("{tag} OK LIST completed\r\n"));
        Reply::new(out)
    }

    fn open(&mut self, tag: &str, args: &[Arg], read_only: bool) -> Reply {
        let name = args.first().and_then(Arg::text).unwrap_or_default();
        let state = self.shared.state();
        let Some(f) = state.folder(&name) else {
            drop(state);
            self.selected = None;
            return Reply::tagged(tag, "NO", "[NONEXISTENT] no such folder");
        };
        let (mode, verb) = if read_only {
            ("READ-ONLY", "EXAMINE")
        } else {
            ("READ-WRITE", "SELECT")
        };
        let text = format!(
            "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n* {} EXISTS\r\n\
             * 0 RECENT\r\n* OK [UIDVALIDITY {}] UIDs valid\r\n\
             * OK [UIDNEXT {}] Predicted next UID\r\n{tag} OK [{mode}] {verb} completed\r\n",
            f.messages.len(),
            f.uidvalidity,
            f.uidnext
        );
        let folder = f.name.clone();
        drop(state);
        self.selected = Some(Selected { folder, read_only });
        Reply::new(text)
    }

    fn append(&mut self, tag: &str, args: &[Arg]) -> Reply {
        let name = args.first().and_then(Arg::text).unwrap_or_default();
        let mut flags = BTreeSet::new();
        let mut date = None;
        let mut raw = None;
        for a in args.iter().skip(1) {
            match a {
                Arg::List(items) => flags.extend(items.iter().filter_map(Arg::text)),
                Arg::Str(s) if raw.is_none() && looks_like_date(s) => {
                    date = parse_internal_date(&String::from_utf8_lossy(s));
                }
                Arg::Str(s) => raw = Some(s.clone()),
                Arg::Atom(_) => {}
            }
        }
        let Some(raw) = raw else {
            return Reply::tagged(tag, "BAD", "APPEND without a message");
        };
        let mut state = self.shared.state();
        let Some(f) = state.folder_mut(&name) else {
            return Reply::tagged(tag, "NO", "[TRYCREATE] no such folder");
        };
        let date = date.unwrap_or_else(OffsetDateTime::now_utc);
        let uid = f.add(raw, date, flags);
        let v = f.uidvalidity;
        let reselected = self
            .selected
            .as_ref()
            .is_some_and(|s| same_folder(&s.folder, &name));
        let exists = if reselected {
            format!("* {} EXISTS\r\n", f.messages.len())
        } else {
            String::new()
        };
        Reply::new(format!(
            "{exists}{tag} OK [APPENDUID {v} {uid}] APPEND completed\r\n"
        ))
    }
}

fn looks_like_date(s: &[u8]) -> bool {
    s.len() < 40 && s.iter().filter(|b| **b == b':').count() == 2 && !s.contains(&b'\n')
}

/// Parses an IMAP date-time, such as `05-Nov-2026 09:14:03 +0000`.
fn parse_internal_date(s: &str) -> Option<OffsetDateTime> {
    let mut parts = s.split_whitespace();
    let day = date(parts.next()?).ok()?;
    let mut hms = parts.next()?.split(':').map(|x| x.parse::<u8>().ok());
    let t = time::Time::from_hms(hms.next()??, hms.next()??, hms.next()??).ok()?;
    let zone = parts.next()?;
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let digits = zone.trim_start_matches(['+', '-']);
    let h: i8 = digits.get(..2)?.parse().ok()?;
    let m: i8 = digits.get(2..4)?.parse().ok()?;
    let offset = time::UtcOffset::from_hms(sign * h, sign * m, 0).ok()?;
    Some(day.with_time(t).assume_offset(offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_append_date_parses() {
        let d = parse_internal_date("05-Nov-2026 09:14:03 -0100").unwrap();
        assert_eq!(d.to_offset(time::UtcOffset::UTC).hour(), 10);
        assert!(looks_like_date(b"05-Nov-2026 09:14:03 +0000"));
        assert!(!looks_like_date(b"From: a\r\n\r\nx"));
    }
}
