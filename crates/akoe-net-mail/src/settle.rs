//! Settle: the thread's messages moved into the archive folder of the
//! request's own scope by `UID MOVE`, on a connection of the settle's own,
//! between observations (§AR-networks.4, §FS-interfaces.3.3.1).
//!
//! Each declared folder other than Sent and that archive is opened with
//! `SELECT`. Where the mail index holds the thread's messages in it under its
//! current UIDVALIDITY they are moved from there; otherwise they are found by
//! `UID SEARCH HEADER Message-ID` for each `Message-ID` the record holds. A
//! thread with nothing left to move, as those searches show, is `Settled`
//! without a command, so a repeat is success. A message known by a digest
//! alone, or by an id no search may name, is found only by the index, so such
//! a thread is `Failed` only where
//! the index locates none of it: no row in a folder settle moves from, under
//! its UIDVALIDITY, nor in Sent or the archive (§AR-networks.4.1). A server without `MOVE` is
//! refused rather than served by `COPY` and `EXPUNGE`, and `MOVE` carries
//! each message's flags, so `\Seen` stays as it was.

use std::collections::BTreeSet;

use akoe_model::NativeId;
use akoe_model::diagnosis::SettleRefusal;
use akoe_net::settle::{Settle, ThreadRef};

use crate::MoveKnown;
use crate::headers::searchable;
use crate::imap::{Imap, ImapError, quote_id};
use crate::settings::{MailSettings, Server};

/// How many ids one settle search names.
const SEARCH_CHUNK: usize = 16;

fn failed(e: &ImapError) -> Settle {
    Settle::Failed(match e {
        ImapError::Tls(_) | ImapError::NoStartTls => "no verified TLS connection".to_owned(),
        ImapError::Login => "the server refused the login".to_owned(),
        ImapError::Refused(_) | ImapError::Unfinished(_) => "the move did not finish".to_owned(),
    })
}

/// A thread with a message only the index can find, and no row of it there.
fn not_indexed() -> Settle {
    Settle::Failed("the thread's messages are not in the mail index".to_owned())
}

/// `OR`ed `HEADER Message-ID` searches for `ids`, leaving out an id a quoted
/// string cannot carry.
fn ids_query(ids: &[&NativeId]) -> String {
    let keys: Vec<String> = ids
        .iter()
        .filter_map(|id| quote_id(id))
        .map(|q| format!("HEADER Message-ID {q}"))
        .collect();
    let mut q = keys.last().cloned().unwrap_or_default();
    for k in keys.iter().rev().skip(1) {
        q = format!("OR {k} {q}");
    }
    q
}

/// The folders settle moves from: every declared folder but Sent and the
/// archive it moves into.
fn sources(s: &MailSettings, archive: &str) -> Vec<String> {
    let sent = s.folders.sent.as_deref();
    let mut out: Vec<String> = Vec::new();
    for f in &s.folders.incoming {
        if f != archive && Some(f.as_str()) != sent && !out.contains(f) {
            out.push(f.clone());
        }
    }
    out
}

/// Settles `thread` (§AR-networks.4).
pub(crate) async fn settle(s: &MailSettings, moves: &MoveKnown, thread: &ThreadRef) -> Settle {
    if s.server == Server::Gmail {
        return Settle::Refused(SettleRefusal::GmailUnproven);
    }
    // Into the archive of the request's own scope, one the account declares
    // (§FS-interfaces.3.3.1).
    let declared = |a: &&str| s.folders.archives.iter().any(|d| d == a);
    let Some(archive) = thread.archive.as_deref().filter(declared) else {
        return Settle::Refused(SettleRefusal::NoArchiveFolder);
    };
    let mut imap = match Imap::connect(s).await {
        Ok(i) => i,
        Err(e) => return failed(&e),
    };
    let r = run(&mut imap, s, moves, archive, thread).await;
    imap.logout().await;
    r
}

async fn run(
    imap: &mut Imap,
    s: &MailSettings,
    moves: &MoveKnown,
    archive: &str,
    thread: &ThreadRef,
) -> Settle {
    let caps = match imap.capabilities().await {
        Ok(c) => c,
        Err(e) => return failed(&e),
    };
    let offered = caps.contains("MOVE");
    moves.learn(offered);
    if !offered {
        return Settle::Refused(SettleRefusal::NoMove);
    }
    let searchable: Vec<&NativeId> = thread
        .message_ids
        .iter()
        .filter(|id| searchable(id))
        .collect();
    // Only the index can find a message no search may name (§AR-networks.4.1): a row where
    // settle leaves messages, Sent or the archive, shows one already there.
    let digests = searchable.len() < thread.message_ids.len();
    if digests && thread.indexed.is_empty() {
        // Nothing moved: what the index cannot find stays where it is.
        return not_indexed();
    }
    let sent = s.folders.sent.as_deref();
    let mut located = thread
        .indexed
        .iter()
        .any(|l| l.folder == archive || Some(l.folder.as_str()) == sent);
    let mut moved_any = false;
    for folder in sources(s, archive) {
        let v = match imap.select(&folder).await {
            Ok(v) => v,
            Err(e) => return failed(&e),
        };
        let indexed: BTreeSet<u32> = thread
            .indexed
            .iter()
            .filter(|l| l.folder == folder && l.uidvalidity == v)
            .map(|l| l.uid)
            .collect();
        located |= !indexed.is_empty();
        let uids: Vec<u32> = if indexed.is_empty() {
            let mut found = BTreeSet::new();
            for chunk in searchable.chunks(SEARCH_CHUNK) {
                match imap.search(&ids_query(chunk)).await {
                    Ok(hits) => found.extend(hits),
                    Err(e) => return failed(&e),
                }
            }
            found.into_iter().collect()
        } else {
            indexed.into_iter().collect()
        };
        if uids.is_empty() {
            continue;
        }
        match imap.uid_move(&uids, archive).await {
            Ok(()) => moved_any = true,
            Err(ImapError::Refused(why)) if !moved_any => {
                return Settle::Refused(SettleRefusal::ServerRefused(why));
            }
            Err(e) => return failed(&e),
        }
    }
    if digests && !located {
        // §AR-networks.4: an empty mail index never shows a thread settled.
        return not_indexed();
    }
    Settle::Settled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settle_searches_every_id_it_holds() {
        let (a, b) = (
            "<a@example.org>".parse().unwrap(),
            "<b@example.org>".parse().unwrap(),
        );
        assert_eq!(
            ids_query(&[&a, &b]),
            "OR HEADER Message-ID \"<a@example.org>\" HEADER Message-ID \"<b@example.org>\""
        );
    }
}
