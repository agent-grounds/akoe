//! One IMAP connection over verified TLS, implicit or by `STARTTLS`, with a
//! timeout on every step, on async-imap (§AR-networks.4, §FS-privacy.1).
//!
//! Nothing here retries: a step that does not finish is an error, and the
//! caller fails the whole observation, the settle or the follow-up with it
//! (§FS-record.1.2). No async-imap type leaves this module
//! (§FS-interfaces.6).

use std::collections::BTreeSet;
use std::future::Future;
use std::time::Duration;

use async_imap::types::Flag;
use async_imap::{Authenticator, Client, Session};
use futures::TryStreamExt;
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use akoe_model::{NativeId, Timestamp};

use crate::settings::{MailSettings, Secret, Security};
use crate::tls::{self, TlsError};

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
    /// The server answered `NO` or `BAD`.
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

/// What one `FETCH` answer carried.
#[derive(Debug, Clone, Default)]
pub(crate) struct Fetched {
    pub(crate) uid: u32,
    pub(crate) flags: Vec<String>,
    pub(crate) internal_date: Option<Timestamp>,
    pub(crate) size: Option<u32>,
    pub(crate) header: Option<Vec<u8>>,
    pub(crate) body: Option<Vec<u8>>,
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

/// The UIDs as a compact set, such as `4012,4015:4017`.
pub(crate) fn uid_set(uids: &[u32]) -> String {
    let mut sorted: Vec<u32> = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        let mut end = start;
        while i + 1 < sorted.len() && sorted[i + 1] == end + 1 {
            i += 1;
            end = sorted[i];
        }
        out.push(if start == end {
            start.to_string()
        } else {
            format!("{start}:{end}")
        });
        i += 1;
    }
    out.join(",")
}

fn escaped(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A native id as an IMAP quoted string; a native id holds no control
/// character, so it cannot end the command line it is written into.
pub(crate) fn quote_id(id: &NativeId) -> String {
    escaped(id.as_str())
}

/// Text as an IMAP quoted string, or `None` where it holds a control
/// character: a quoted string carries no CR or LF (RFC 3501 section 9), and
/// one written raw would end the command and start another.
pub(crate) fn quote(s: &str) -> Option<String> {
    (!s.chars().any(char::is_control)).then(|| escaped(s))
}

/// The answers of one `UID FETCH` with one entry per UID, in the order the
/// UIDs first came. A server may send another session's change to a message
/// as an untagged `FETCH` of its own during the command (RFC 3501 7.4.2),
/// carrying only `FLAGS`, so each item is taken from whichever answer carries
/// it, and the flags from the last answer that carries any or nothing else.
fn merge(fetched: Vec<Fetched>) -> Vec<Fetched> {
    let mut out: Vec<Fetched> = Vec::with_capacity(fetched.len());
    for f in fetched {
        let Some(m) = out.iter_mut().find(|m| m.uid == f.uid) else {
            out.push(f);
            continue;
        };
        let bare =
            f.header.is_none() && f.body.is_none() && f.internal_date.is_none() && f.size.is_none();
        if !f.flags.is_empty() || bare {
            m.flags = f.flags;
        }
        m.internal_date = m.internal_date.or(f.internal_date);
        m.size = m.size.or(f.size);
        m.header = m.header.take().or(f.header);
        m.body = m.body.take().or(f.body);
    }
    out
}

fn flag_text(f: Flag<'_>) -> String {
    match f {
        Flag::Seen => "\\Seen".to_owned(),
        Flag::Answered => "\\Answered".to_owned(),
        Flag::Flagged => "\\Flagged".to_owned(),
        Flag::Deleted => "\\Deleted".to_owned(),
        Flag::Draft => "\\Draft".to_owned(),
        Flag::Recent => "\\Recent".to_owned(),
        Flag::MayCreate => "\\*".to_owned(),
        Flag::Custom(c) => c.into_owned(),
    }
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

    /// The server's capabilities, in upper case.
    pub(crate) async fn capabilities(&mut self) -> Result<BTreeSet<String>, ImapError> {
        let s = &mut self.session;
        timed(self.timeout, async {
            let caps = s.capabilities().await?;
            Ok(caps
                .iter()
                .map(|c| match c {
                    async_imap::types::Capability::Atom(a) => a.to_ascii_uppercase(),
                    async_imap::types::Capability::Imap4rev1 => "IMAP4REV1".to_owned(),
                    async_imap::types::Capability::Auth(a) => format!("AUTH={a}"),
                })
                .collect())
        })
        .await
    }

    /// Every folder the server lists, with the attributes it gives each, in
    /// upper case, such as `\SENT` (RFC 6154); pairing offers them
    /// (§FS-record.7).
    pub(crate) async fn list(&mut self) -> Result<Vec<(String, Vec<String>)>, ImapError> {
        use async_imap::types::NameAttribute as A;
        let s = &mut self.session;
        timed(self.timeout, async {
            let names: Vec<_> = s.list(Some(""), Some("*")).await?.try_collect().await?;
            Ok(names
                .iter()
                .map(|n| {
                    let attributes = n
                        .attributes()
                        .iter()
                        .map(|a| match a {
                            A::NoInferiors => "\\NOINFERIORS".to_owned(),
                            A::NoSelect => "\\NOSELECT".to_owned(),
                            A::Marked => "\\MARKED".to_owned(),
                            A::Unmarked => "\\UNMARKED".to_owned(),
                            A::All => "\\ALL".to_owned(),
                            A::Archive => "\\ARCHIVE".to_owned(),
                            A::Drafts => "\\DRAFTS".to_owned(),
                            A::Flagged => "\\FLAGGED".to_owned(),
                            A::Junk => "\\JUNK".to_owned(),
                            A::Sent => "\\SENT".to_owned(),
                            A::Trash => "\\TRASH".to_owned(),
                            A::Extension(e) => e.to_ascii_uppercase(),
                            _ => String::new(),
                        })
                        .collect();
                    (n.name().to_owned(), attributes)
                })
                .collect())
        })
        .await
    }

    /// Opens `folder` read-only with `EXAMINE` and returns its UIDVALIDITY.
    pub(crate) async fn examine(&mut self, folder: &str) -> Result<u32, ImapError> {
        self.open_folder(folder, true).await
    }

    /// Opens `folder` read-write with `SELECT`, which only settle does.
    pub(crate) async fn select(&mut self, folder: &str) -> Result<u32, ImapError> {
        self.open_folder(folder, false).await
    }

    async fn open_folder(&mut self, folder: &str, read_only: bool) -> Result<u32, ImapError> {
        let s = &mut self.session;
        let mailbox = timed(self.timeout, async {
            Ok(if read_only {
                s.examine(folder).await?
            } else {
                s.select(folder).await?
            })
        })
        .await?;
        let v = mailbox
            .uid_validity
            .ok_or_else(|| ImapError::Unfinished("no UIDVALIDITY".to_owned()))?;
        self.open = Some((folder.to_owned(), v));
        Ok(v)
    }

    /// The folder open now and its UIDVALIDITY.
    pub(crate) fn open(&self) -> Option<(&str, u32)> {
        self.open.as_ref().map(|(f, v)| (f.as_str(), *v))
    }

    /// `UID SEARCH <query>` in the open folder.
    pub(crate) async fn search(&mut self, query: &str) -> Result<BTreeSet<u32>, ImapError> {
        let s = &mut self.session;
        timed(self.timeout, async {
            Ok(s.uid_search(query).await?.into_iter().collect())
        })
        .await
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
        let set = uid_set(uids);
        let s = &mut self.session;
        let fetches = timed(self.timeout, async {
            let stream = s.uid_fetch(&set, items).await?;
            Ok(stream.try_collect::<Vec<_>>().await?)
        })
        .await?;
        let mut out = Vec::new();
        for f in fetches {
            let Some(uid) = f.uid.filter(|u| uids.contains(u)) else {
                continue;
            };
            let internal_date = f.internal_date().and_then(|d| {
                let nanos = i128::from(d.timestamp()) * 1_000_000_000
                    + i128::from(d.timestamp_subsec_nanos());
                Timestamp::from_unix_nanos(nanos)
            });
            out.push(Fetched {
                uid,
                flags: f.flags().map(flag_text).collect(),
                internal_date,
                size: f.size,
                header: f.header().map(<[u8]>::to_vec),
                body: f.body().map(<[u8]>::to_vec),
            });
        }
        Ok(merge(out))
    }

    /// `UID MOVE <uids> <dest>` from the open folder.
    pub(crate) async fn uid_move(&mut self, uids: &[u32], dest: &str) -> Result<(), ImapError> {
        let set = uid_set(uids);
        let s = &mut self.session;
        timed(self.timeout, async { Ok(s.uid_mv(&set, dest).await?) }).await
    }

    /// `UID STORE <uids> <query>` in the open folder: a Gmail label only.
    pub(crate) async fn uid_store(&mut self, uids: &[u32], query: &str) -> Result<(), ImapError> {
        let set = uid_set(uids);
        let s = &mut self.session;
        timed(self.timeout, async {
            let stream = s.uid_store(&set, query).await?;
            stream.try_collect::<Vec<_>>().await?;
            Ok(())
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_for_one_uid_are_merged_whichever_comes_first() {
        // §AR-networks.4: a flags-only answer neither hides a header nor a body.
        let full = Fetched {
            uid: 4012,
            flags: vec![],
            internal_date: Some("2026-11-10T09:14:03Z".parse().unwrap()),
            size: Some(900),
            header: Some(b"Subject: Crates\r\n".to_vec()),
            body: Some(b"Ten crates.".to_vec()),
        };
        let seen = Fetched {
            uid: 4012,
            flags: vec!["\\Seen".into()],
            ..Fetched::default()
        };
        let other = Fetched {
            uid: 4013,
            ..full.clone()
        };
        for answers in [
            vec![seen.clone(), full.clone(), other.clone()],
            vec![full.clone(), seen.clone(), other.clone()],
        ] {
            let m = merge(answers);
            assert_eq!(m.iter().map(|f| f.uid).collect::<Vec<_>>(), [4012, 4013]);
            assert_eq!(m[0].header, full.header);
            assert_eq!(m[0].body, full.body);
            assert_eq!(m[0].internal_date, full.internal_date);
            assert_eq!(m[0].size, Some(900));
            assert_eq!(m[0].flags, ["\\Seen"]);
        }
        // A later answer that clears every flag is the newest word on them.
        let unseen = Fetched {
            uid: 4012,
            ..Fetched::default()
        };
        let m = merge(vec![full.clone(), seen, unseen]);
        assert!(m[0].flags.is_empty());
    }

    #[test]
    fn uid_sets_are_compact() {
        assert_eq!(uid_set(&[4015, 4012, 4016, 4017]), "4012,4015:4017");
        assert_eq!(uid_set(&[7]), "7");
        assert_eq!(quote("<a\"1@x>").unwrap(), "\"<a\\\"1@x>\"");
        let id: NativeId = "<a\"1@x>".parse().unwrap();
        assert_eq!(quote_id(&id), "\"<a\\\"1@x>\"");
    }

    #[test]
    fn no_quoted_string_carries_a_line_break() {
        // §AR-networks.4.1: a label with CR LF would start a command of its own.
        for s in [
            "Leads\r\nA1 UID MOVE 1:* Trash",
            "a\nb",
            "a\rb",
            "a\0b",
            "a\tb",
        ] {
            assert_eq!(quote(s), None, "{s:?}");
        }
        assert_eq!(quote("Café \\ \"x\"").unwrap(), "\"Café \\\\ \\\"x\\\"\"");
    }
}
