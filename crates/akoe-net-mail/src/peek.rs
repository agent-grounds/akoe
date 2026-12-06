//! What the send path reads from the server outside an observation, each on an
//! IMAP connection of its own with `EXAMINE` and `BODY.PEEK`, so nothing on the
//! server changes: a reply's newest message's headers where the mail index
//! lacks them (§AR-networks.4), and the words of the message a stale refusal
//! names (§AR-ledger.2, §AR-store.4).
//!
//! Both find the message by `UID SEARCH HEADER Message-ID` in each declared
//! folder, the incoming ones first, then Sent and every scope's archive, and read the
//! first copy found. A digest, or an id holding a byte past 7-bit, is never
//! searched for (§AR-networks.4.1), so a message known only by one cannot be
//! read here. No log line carries the id,
//! a header or a word (§FS-privacy.2.3).

use akoe_model::NativeId;
use akoe_model::mail::MailHeaders;
use akoe_net::observation::ReadFailure;

use crate::headers::{self, searchable};
use crate::imap::{Imap, quote_id};
use crate::settings::MailSettings;

/// The folders searched, in order, each with whether it is Sent.
fn folders(s: &MailSettings) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    let sent = s.folders.sent.as_deref();
    let all = s.folders.incoming.iter().map(String::as_str);
    let archives = s.folders.archives.iter().map(String::as_str);
    for f in all.chain(sent).chain(archives) {
        if !out.iter().any(|(o, _)| o == f) {
            out.push((f.to_owned(), Some(f) == sent));
        }
    }
    out
}

/// The first folder holding `id`, whether it is Sent, and the message's UID;
/// the folder is left open.
async fn find(imap: &mut Imap, s: &MailSettings, id: &NativeId) -> Option<(bool, u32)> {
    let query = format!("HEADER Message-ID {}", quote_id(id)?);
    for (folder, sent) in folders(s) {
        imap.examine(&folder).await.ok()?;
        let found = imap.search(&query).await.ok()?;
        if let Some(uid) = found.into_iter().next() {
            return Some((sent, uid));
        }
    }
    None
}

/// The headers of message `id`, fetched as a read's step 3 fetches them
/// (§AR-networks.4); an error when the fetch did not finish or found no copy.
pub(crate) async fn headers(s: &MailSettings, id: &NativeId) -> Result<MailHeaders, ReadFailure> {
    let unread = || ReadFailure::incomplete("the read of the newest message's headers");
    if !searchable(id) {
        return Err(unread());
    }
    let mut imap = Imap::connect(s).await.map_err(|_| unread())?;
    let got = async {
        let (sent, uid) = find(&mut imap, s, id).await?;
        let fetched = imap.fetch(&[uid], &headers::fetch_items(sent)).await.ok()?;
        let bytes = fetched.into_iter().find_map(|f| f.header)?;
        let mut h = headers::parse(&bytes, sent).headers;
        h.message_id = Some(id.clone());
        Some(h)
    }
    .await;
    imap.logout().await;
    tracing::info!(found = got.is_some(), "mail header fetch finished");
    got.ok_or_else(unread)
}

/// The words of message `id`, as every read reports them, from a
/// `BODY.PEEK[]`; none when the read did not finish or found no copy.
pub(crate) async fn words(s: &MailSettings, id: &NativeId) -> Option<String> {
    if !searchable(id) {
        return None;
    }
    let mut imap = Imap::connect(s).await.ok()?;
    let got = async {
        let (_, uid) = find(&mut imap, s, id).await?;
        let fetched = imap.fetch(&[uid], "(UID BODY.PEEK[])").await.ok()?;
        let raw = fetched.into_iter().find_map(|f| f.body)?;
        Some(crate::body::parse(&raw).words.trim().to_owned())
    }
    .await;
    imap.logout().await;
    tracing::info!(found = got.is_some(), "mail words read finished");
    got
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Endpoint, Login, MailFolders, Secret, Security, Server, Trust};
    use std::time::Duration;

    #[test]
    fn the_incoming_folders_come_first_then_sent_and_the_archive() {
        let endpoint = Endpoint {
            host: "imap.example.org".into(),
            port: 993,
            security: Security::Implicit,
        };
        let s = MailSettings {
            imap: endpoint.clone(),
            smtp: endpoint,
            login: Login {
                user: "owner@example.org".into(),
                secret: Secret::AppPassword("x".into()),
            },
            trust: Trust::WebPki,
            timeout: Duration::from_secs(1),
            folders: MailFolders {
                incoming: vec!["INBOX".into(), "Archive".into()],
                sent: Some("Sent".into()),
                archives: vec!["Archive".into()],
            },
            server: Server::Imap,
            hello_name: "localhost".into(),
        };
        assert_eq!(
            folders(&s),
            vec![
                ("INBOX".to_owned(), false),
                ("Archive".to_owned(), false),
                ("Sent".to_owned(), true)
            ]
        );
    }
}
