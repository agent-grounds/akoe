//! Work an accepted mail operation owes, each on an IMAP connection of its
//! own and never by sending again (§AR-ledger.3, §FS-sending.11).
//!
//! The Sent filing first searches the folder for the operation's
//! `Message-ID` and appends the frozen bytes, marked `\Seen`, only where no
//! copy is there, since an `APPEND` that timed out may have been stored. A
//! server that files submitted mail itself, as Gmail does, owes none. A label
//! is a Gmail label set by `UID STORE +X-GM-LABELS`; a server without labels
//! owes nothing for it.

use akoe_net::send::{FollowUp, FollowUpKind, Transient};

use crate::imap::{Imap, ImapError, quote};
use crate::settings::{MailSettings, Server};

fn transient(what: &str) -> impl Fn(ImapError) -> Transient + '_ {
    move |_| Transient(what.to_owned())
}

/// The search for the operation's copy in the open folder.
fn by_id(id: &str) -> String {
    format!("HEADER Message-ID {}", quote(id))
}

/// Runs one follow-up (§AR-ledger.3).
pub(crate) async fn run(s: &MailSettings, f: &FollowUp) -> Result<(), Transient> {
    let needs_imap = match &f.kind {
        FollowUpKind::SentFiling { .. } => !s.files_sent_itself(),
        FollowUpKind::Label { .. } => s.server == Server::Gmail,
    };
    if !needs_imap {
        return Ok(());
    }
    let Some(id) = &f.frozen.native_id else {
        return Err(Transient("the operation has no Message-ID".to_owned()));
    };
    let mut imap = Imap::connect(s)
        .await
        .map_err(transient("the IMAP connection"))?;
    let r = match &f.kind {
        FollowUpKind::SentFiling { folder } => file(&mut imap, folder, id.as_str(), f).await,
        FollowUpKind::Label { label } => {
            let folder = s.folders.sent.as_deref().unwrap_or("[Gmail]/Sent Mail");
            labelled(&mut imap, folder, id.as_str(), label).await
        }
    };
    imap.logout().await;
    r
}

async fn file(imap: &mut Imap, folder: &str, id: &str, f: &FollowUp) -> Result<(), Transient> {
    imap.examine(folder)
        .await
        .map_err(transient("opening the Sent folder"))?;
    let found = imap
        .search(&by_id(id))
        .await
        .map_err(transient("searching the Sent folder"))?;
    if !found.is_empty() {
        return Ok(());
    }
    imap.append(folder, "(\\Seen)", &f.frozen.bytes)
        .await
        .map_err(transient("appending to the Sent folder"))
}

async fn labelled(imap: &mut Imap, folder: &str, id: &str, label: &str) -> Result<(), Transient> {
    imap.select(folder)
        .await
        .map_err(transient("opening the Sent folder"))?;
    let found: Vec<u32> = imap
        .search(&by_id(id))
        .await
        .map_err(transient("searching the Sent folder"))?
        .into_iter()
        .collect();
    if found.is_empty() {
        return Err(Transient("the sent copy is not there yet".to_owned()));
    }
    imap.uid_store(&found, &format!("+X-GM-LABELS ({})", quote(label)))
        .await
        .map_err(transient("setting the label"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_is_searched_by_its_message_id() {
        assert_eq!(
            by_id("<akoe.7.3f9c@example.org>"),
            "HEADER Message-ID \"<akoe.7.3f9c@example.org>\""
        );
    }
}
