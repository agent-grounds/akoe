//! One IMAP connection over verified TLS, implicit or by `STARTTLS`, with a
//! timeout on every step, on async-imap (§AR-networks.4, §FS-privacy.1).
//!
//! Nothing here retries: a step that does not finish is an error, and the
//! caller fails the whole observation, the settle or the follow-up with it
//! (§FS-record.1.2). A step finishes only on its own tagged `OK`: a `NO` or
//! `BAD` refuses it, whatever untagged answers came first (§AR-networks.4.1).
//! async-imap's helpers for `CAPABILITY`, `LIST`, `UID SEARCH`, `UID FETCH`
//! and `UID STORE` end at the tagged answer without reading its status, and
//! those for `EXAMINE` and `SELECT` fail on an untagged `NO`, so those
//! commands are sent and their answers read here ([`Imap::run`]). No
//! async-imap type leaves this module (§FS-interfaces.6).

use std::collections::BTreeSet;
use std::future::Future;
use std::time::Duration;

use async_imap::imap_proto::{Capability, MailboxDatum, Response, ResponseCode, Status};
use async_imap::{Authenticator, Client, Session};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use crate::settings::{MailSettings, Secret, Security};
use crate::tls::{self, TlsError};

mod answers;
mod syntax;

pub(crate) use answers::Fetched;
use answers::{attribute_text, fetched, merge, server_text};
pub(crate) use syntax::{quote, quote_id, uid_set, utf7};

/// Why an IMAP step failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ImapError {
    /// No verified TLS: the certificate failed, or no `STARTTLS` was offered;
    /// no credential was sent.
    #[error("{0}")]
    Tls(TlsError),
    /// The server refused `STARTTLS`.
    #[error("the server offers no STARTTLS")]
    NoStartTls,
    /// The server refused the login.
    #[error("the server refused the login")]
    Login,
    /// The server answered `NO` or `BAD`; for a command [`Imap::run`] sends,
    /// with the text after the status as the server sent it.
    #[error("the server refused: {0}")]
    Refused(String),
    /// The step did not finish: a timeout, a dropped connection, a reply
    /// that does not parse.
    #[error("the step did not finish: {0}")]
    Unfinished(String),
}

impl From<async_imap::error::Error> for ImapError {
    fn from(e: async_imap::error::Error) -> Self {
        use async_imap::error::Error as E;
        match e {
            E::No(t) | E::Bad(t) => ImapError::Refused(t),
            other => ImapError::Unfinished(other.to_string()),
        }
    }
}

type Stream = TlsStream<TcpStream>;

/// An authenticated IMAP connection.
pub(crate) struct Imap {
    session: Session<Stream>,
    timeout: Duration,
    open: Option<(String, u32)>,
}

struct XOAuth2<'a> {
    user: &'a str,
    token: &'a str,
}

impl Authenticator for XOAuth2<'_> {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> String {
        format!("user={}\x01auth=Bearer {}\x01\x01", self.user, self.token)
    }
}

async fn timed<T, F>(timeout: Duration, f: F) -> Result<T, ImapError>
where
    F: Future<Output = Result<T, ImapError>>,
{
    tokio::time::timeout(timeout, f)
        .await
        .unwrap_or_else(|_| Err(ImapError::Unfinished("timed out".to_owned())))
}

impl Imap {
    /// Connects, secures and logs in; refuses before any credential where TLS
    /// does not verify (§FS-privacy.1).
    pub(crate) async fn connect(s: &MailSettings) -> Result<Self, ImapError> {
        let t = s.timeout;
        let host = s.imap.host.as_str();
        let tcp = tls::tcp(host, s.imap.port, t)
            .await
            .map_err(ImapError::Tls)?;
        let stream = match s.imap.security {
            Security::Implicit => {
                let stream = tls::handshake(&s.trust, host, tcp, t)
                    .await
                    .map_err(ImapError::Tls)?;
                let mut client = Client::new(stream);
                greeting(&mut client, t).await?;
                client
            }
            Security::StartTls => {
                let mut plain = Client::new(tcp);
                greeting(&mut plain, t).await?;
                timed(t, async {
                    plain
                        .run_command_and_check_ok("STARTTLS", None)
                        .await
                        .map_err(|_| ImapError::NoStartTls)
                })
                .await?;
                let stream = tls::handshake(&s.trust, host, plain.into_inner(), t)
                    .await
                    .map_err(ImapError::Tls)?;
                Client::new(stream)
            }
        };
        let user = s.login.user.as_str();
        let login = async {
            let r = match &s.login.secret {
                Secret::AppPassword(p) => stream.login(user, p).await,
                Secret::OAuth(token) => {
                    stream
                        .authenticate("XOAUTH2", XOAuth2 { user, token })
                        .await
                }
            };
            r.map_err(|(e, _)| match ImapError::from(e) {
                ImapError::Refused(_) => ImapError::Login,
                other => other,
            })
        };
        let session = timed(t, login).await?;
        Ok(Self {
            session,
            timeout: t,
            open: None,
        })
    }

    /// Sends `command` and hands every answer before its own tagged one to
    /// `each`. Only that tagged `OK` finishes the step: a `NO` or `BAD` is a
    /// refusal carrying the server's text, whatever came before it, so a
    /// refused search is never an empty one and a refused fetch never a
    /// message gone (§AR-networks.4.1).
    async fn run<F>(&mut self, command: &str, mut each: F) -> Result<(), ImapError>
    where
        F: FnMut(&Response<'_>) + Send,
    {
        let s = &mut self.session;
        timed(self.timeout, async {
            let id = s.run_command(command).await?;
            loop {
                let answer = s
                    .read_response()
                    .await
                    .map_err(|e| ImapError::Unfinished(e.to_string()))?
                    .ok_or_else(|| ImapError::Unfinished("the connection closed".to_owned()))?;
                match answer.parsed() {
                    Response::Done { tag, status, .. } if *tag == id => {
                        return match status {
                            Status::Ok => Ok(()),
                            Status::No | Status::Bad => {
                                Err(ImapError::Refused(server_text(answer.borrow_owner())))
                            }
                            other => Err(ImapError::Unfinished(format!("tagged {other:?}"))),
                        };
                    }
                    other => each(other),
                }
            }
        })
        .await
    }

    /// The server's capabilities, in upper case.
    pub(crate) async fn capabilities(&mut self) -> Result<BTreeSet<String>, ImapError> {
        let mut caps = BTreeSet::new();
        self.run("CAPABILITY", |r| {
            if let Response::Capabilities(listed) = r {
                caps.extend(listed.iter().map(|c| match c {
                    Capability::Atom(a) => a.to_ascii_uppercase(),
                    Capability::Imap4rev1 => "IMAP4REV1".to_owned(),
                    Capability::Auth(a) => format!("AUTH={a}"),
                }));
            }
        })
        .await?;
        Ok(caps)
    }

    /// Every folder the server lists, with the attributes it gives each, in
    /// upper case, such as `\SENT` (RFC 6154); pairing offers them
    /// (§FS-record.7).
    pub(crate) async fn list(&mut self) -> Result<Vec<(String, Vec<String>)>, ImapError> {
        let mut out = Vec::new();
        self.run("LIST \"\" *", |r| {
            if let Response::MailboxData(MailboxDatum::List {
                name_attributes,
                name,
                ..
            }) = r
            {
                let attributes = name_attributes.iter().map(attribute_text).collect();
                out.push((name.to_string(), attributes));
            }
        })
        .await?;
        Ok(out)
    }

    /// Opens `folder` read-only with `EXAMINE` and returns its UIDVALIDITY.
    pub(crate) async fn examine(&mut self, folder: &str) -> Result<u32, ImapError> {
        self.open_folder(folder, true).await
    }

    /// Opens `folder` read-write with `SELECT`, which only settle does.
    pub(crate) async fn select(&mut self, folder: &str) -> Result<u32, ImapError> {
        self.open_folder(folder, false).await
    }

    /// `EXAMINE` or `SELECT`, sent through [`Imap::run`]: an untagged `NO`,
    /// such as a quota alert as the folder opens, is a warning (RFC 3501
    /// 7.1.2), and only the tagged answer decides (§AR-networks.4.1).
    async fn open_folder(&mut self, folder: &str, read_only: bool) -> Result<u32, ImapError> {
        // A server leaves no folder open after a failed open (RFC 3501 6.3.1).
        self.open = None;
        let Some(name) = quote(folder) else {
            return Err(ImapError::Unfinished(
                "the folder name holds a control character".into(),
            ));
        };
        let verb = if read_only { "EXAMINE" } else { "SELECT" };
        let mut validity = None;
        self.run(&format!("{verb} {name}"), |r| {
            if let Response::Data {
                status: Status::Ok,
                code: Some(ResponseCode::UidValidity(v)),
                ..
            } = r
            {
                validity = Some(*v);
            }
        })
        .await?;
        let v = validity.ok_or_else(|| ImapError::Unfinished("no UIDVALIDITY".to_owned()))?;
        self.open = Some((folder.to_owned(), v));
        Ok(v)
    }

    /// The folder open now and its UIDVALIDITY.
    pub(crate) fn open(&self) -> Option<(&str, u32)> {
        self.open.as_ref().map(|(f, v)| (f.as_str(), *v))
    }

    /// `UID SEARCH <query>` in the open folder.
    pub(crate) async fn search(&mut self, query: &str) -> Result<BTreeSet<u32>, ImapError> {
        let mut found = BTreeSet::new();
        self.run(&format!("UID SEARCH {query}"), |r| {
            if let Response::MailboxData(MailboxDatum::Search(uids)) = r {
                found.extend(uids.iter().copied());
            }
        })
        .await?;
        Ok(found)
    }

    /// `UID FETCH <uids> <items>` in the open folder; answers for UIDs not
    /// asked for are dropped, and those for one UID are merged into one.
    pub(crate) async fn fetch(
        &mut self,
        uids: &[u32],
        items: &str,
    ) -> Result<Vec<Fetched>, ImapError> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        self.run(&format!("UID FETCH {} {items}", uid_set(uids)), |r| {
            if let Response::Fetch(_, attributes) = r
                && let Some(f) = fetched(attributes).filter(|f| uids.contains(&f.uid))
            {
                out.push(f);
            }
        })
        .await?;
        Ok(merge(out))
    }

    /// `UID MOVE <uids> <dest>` from the open folder; a refusal carries the
    /// server's reason (§FS-interfaces.3.3.1).
    pub(crate) async fn uid_move(&mut self, uids: &[u32], dest: &str) -> Result<(), ImapError> {
        let Some(dest) = quote(dest) else {
            return Err(ImapError::Unfinished(
                "the folder name holds a control character".into(),
            ));
        };
        self.run(&format!("UID MOVE {} {dest}", uid_set(uids)), |_| {})
            .await
    }

    /// `UID STORE <uids> <query>` in the open folder: a Gmail label only.
    pub(crate) async fn uid_store(&mut self, uids: &[u32], query: &str) -> Result<(), ImapError> {
        self.run(&format!("UID STORE {} {query}", uid_set(uids)), |_| {})
            .await
    }

    /// `APPEND <folder> <flags> {bytes}`.
    pub(crate) async fn append(
        &mut self,
        folder: &str,
        flags: &str,
        bytes: &[u8],
    ) -> Result<(), ImapError> {
        let s = &mut self.session;
        timed(self.timeout, async {
            Ok(s.append(folder, Some(flags), None, bytes).await?)
        })
        .await
    }

    /// Logs out, ignoring a server that does not answer.
    pub(crate) async fn logout(mut self) {
        let _ = tokio::time::timeout(self.timeout, self.session.logout()).await;
    }
}

async fn greeting<T>(client: &mut Client<T>, t: Duration) -> Result<(), ImapError>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + std::fmt::Debug + Send,
{
    timed(t, async {
        match client.read_response().await {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(ImapError::Unfinished("no greeting".to_owned())),
            Err(e) => Err(ImapError::Unfinished(e.to_string())),
        }
    })
    .await
}
