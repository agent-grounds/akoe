//! What the send path reads from the server outside an observation, each on an
//! IMAP connection of its own with `EXAMINE` and `BODY.PEEK`, so nothing on the
//! server changes: a reply's newest message's headers where the mail index
//! lacks them (§AR-networks.4), and the words of the message a stale refusal
//! names (§AR-ledger.2, §AR-store.4).
//!
//! Both find the message by `UID SEARCH HEADER Message-ID` in each declared
//! folder and read the copy that speaks for it, as a read reports it: its
//! copy in Sent or a scope's own `sent`, which are searched first, else the
//! first whose `From` is one of the owner's identities, else the first found,
//! the incoming folders searched before every scope's archive
//! (§AR-networks.4.1). So a list's copy of a message, under the same
//! `Message-ID`, never addresses a reply. A digest, or an id holding a byte
//! past 7-bit, is never searched for (§AR-networks.4.1), so a message known
//! only by one cannot be read here. No log line carries the id, a header or a
//! word (§FS-privacy.2.3).

use akoe_model::NativeId;
use akoe_model::mail::MailHeaders;
use akoe_net::observation::ReadFailure;

use crate::headers::{self, searchable};
use crate::imap::{Imap, quote_id};
use crate::settings::MailSettings;

/// The folders searched, in order, each with whether it is Sent: Sent and
/// every scope's own `sent`, whose copy speaks for a message, then the rest
/// in reading order, the incoming ones before the archives
/// (§AR-networks.4.1, §FS-record.7.3).
fn folders(s: &MailSettings) -> Vec<(String, bool)> {
    let order = s.folders.reading_order();
    let (sent, rest): (Vec<&str>, Vec<&str>) = order.iter().partition(|f| s.folders.is_sent(f));
    let sent = sent.into_iter().map(|f| (f.to_owned(), true));
    sent.chain(rest.into_iter().map(|f| (f.to_owned(), false)))
        .collect()
}

/// A search or fetch that did not finish.
struct Unfinished;

/// Opens `folder` with `EXAMINE` unless it is the one open.
async fn open(imap: &mut Imap, folder: &str) -> Result<(), Unfinished> {
    if imap.open().map(|(f, _)| f) != Some(folder) {
        imap.examine(folder).await.map_err(|_| Unfinished)?;
    }
    Ok(())
}

/// One copy of a message: its folder, whether that is Sent, its UID, and its
/// headers where they were fetched to learn whose copy it is.
struct Copy {
    folder: String,
    sent: bool,
    uid: u32,
    header: Option<Vec<u8>>,
}

/// The copy of `id` that speaks for it (§AR-networks.4.1): its copy in Sent,
/// else the first whose `From` is one of the owner's identities, else the
/// first found; none when every folder was searched and none holds it. Only
/// where several copies are found are their headers fetched to choose, and a
/// copy whose fetch returns nothing is gone from its folder and passed over.
/// An id that cannot be written into a quoted string is never searched for
/// (§AR-networks.4.1), so it is a search that did not finish.
async fn find(
    imap: &mut Imap,
    s: &MailSettings,
    id: &NativeId,
) -> Result<Option<Copy>, Unfinished> {
    let query = format!("HEADER Message-ID {}", quote_id(id).ok_or(Unfinished)?);
    let mut found: Vec<Copy> = Vec::new();
    for (folder, sent) in folders(s) {
        imap.examine(&folder).await.map_err(|_| Unfinished)?;
        let hits = imap.search(&query).await.map_err(|_| Unfinished)?;
        if let Some(uid) = hits.into_iter().next() {
            found.push(Copy {
                folder,
                sent,
                uid,
                header: None,
            });
            // The Sent folders are searched first, and a copy there speaks.
            if sent {
                break;
            }
        }
    }
    if found.len() < 2 {
        return Ok(found.pop());
    }
    let owner: Vec<String> = s.owner.iter().map(|o| o.as_str().to_lowercase()).collect();
    let mut first = None;
    for mut copy in found {
        open(imap, &copy.folder).await?;
        let fetched = imap
            .fetch(&[copy.uid], &headers::fetch_items(false))
            .await
            .map_err(|_| Unfinished)?;
        let Some(header) = fetched.into_iter().find_map(|f| f.header) else {
            continue;
        };
        let from = headers::parse(&header, false).headers.from;
        copy.header = Some(header);
        if from.iter().any(|a| owner.contains(a)) {
            return Ok(Some(copy));
        }
        first.get_or_insert(copy);
    }
    Ok(first)
}

/// The headers of message `id`, fetched as a read's step 3 fetches them
/// (§AR-networks.4); none when the search finished and found no copy, or the
/// fetch finished and returned nothing, so the message is gone; an error
/// when either did not finish.
pub(crate) async fn headers(
    s: &MailSettings,
    id: &NativeId,
) -> Result<Option<MailHeaders>, ReadFailure> {
    let unread = || ReadFailure::incomplete("the read of the newest message's headers");
    if !searchable(id) {
        return Err(unread());
    }
    let mut imap = Imap::connect(s).await.map_err(|_| unread())?;
    let got = async {
        let Some(copy) = find(&mut imap, s, id).await? else {
            return Ok(None);
        };
        let bytes = match copy.header {
            Some(bytes) => bytes,
            None => {
                open(&mut imap, &copy.folder).await?;
                let fetched = imap
                    .fetch(&[copy.uid], &headers::fetch_items(copy.sent))
                    .await
                    .map_err(|_| Unfinished)?;
                let Some(bytes) = fetched.into_iter().find_map(|f| f.header) else {
                    return Ok(None);
                };
                bytes
            }
        };
        let mut h = headers::parse(&bytes, copy.sent).headers;
        h.message_id = Some(id.clone());
        Ok(Some(h))
    }
    .await;
    imap.logout().await;
    tracing::info!(
        found = matches!(got, Ok(Some(_))),
        gone = matches!(got, Ok(None)),
        "mail header fetch finished"
    );
    got.map_err(|Unfinished| unread())
}

/// The words of message `id`, as every read reports them, from a
/// `BODY.PEEK[]`; none when the read did not finish or found no copy.
pub(crate) async fn words(s: &MailSettings, id: &NativeId) -> Option<String> {
    if !searchable(id) {
        return None;
    }
    let mut imap = Imap::connect(s).await.ok()?;
    let got = async {
        let copy = find(&mut imap, s, id).await.ok()??;
        open(&mut imap, &copy.folder).await.ok()?;
        let fetched = imap.fetch(&[copy.uid], "(UID BODY.PEEK[])").await.ok()?;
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
    fn sent_comes_first_then_the_incoming_folders_and_the_archive() {
        // §AR-networks.4.1: the copy in Sent speaks first, then reading order.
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
                other_sent: vec![],
                archives: vec!["Archive".into()],
            },
            owner: vec!["owner@example.org".parse().unwrap()],
            server: Server::Imap,
            hello_name: "localhost".into(),
        };
        assert_eq!(
            folders(&s),
            vec![
                ("Sent".to_owned(), true),
                ("INBOX".to_owned(), false),
                ("Archive".to_owned(), false)
            ]
        );
        // §AR-networks.4.1: a scope's own `sent` is searched with Sent, before the rest.
        let mut s = s;
        s.folders.other_sent = vec!["Sent/Sourcing".into()];
        let order: Vec<(&str, bool)> = vec![
            ("Sent", true),
            ("Sent/Sourcing", true),
            ("INBOX", false),
            ("Archive", false),
        ];
        let found = folders(&s);
        let found: Vec<(&str, bool)> = found.iter().map(|(f, x)| (f.as_str(), *x)).collect();
        assert_eq!(found, order);
    }
}
