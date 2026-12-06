//! Pairing's check of a mail account: connect over verified TLS, log in with
//! the app password the person typed, and list the folders the activation
//! offers (§FS-privacy.1, §FS-record.7).
//!
//! It reads nothing and changes nothing at the server: no folder is opened,
//! so no flag moves (§AR-networks.4). A server whose certificate does not
//! verify, or that offers no TLS, is refused before the password is sent. No
//! log line carries the login, the password or a folder's name
//! (§FS-privacy.2.3).

use crate::imap::{Imap, ImapError};
use crate::settings::MailSettings;

/// A folder the server lists, as the activation offers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedFolder {
    /// Its name, as the scope writes it.
    pub name: String,
    /// The special use the server declares for it (RFC 6154), if any.
    pub special: Option<SpecialUse>,
}

/// The special uses the activation preselects by (§FS-record.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialUse {
    /// `\Sent`: the owner's own messages.
    Sent,
    /// `\Archive`: where settle may move threads.
    Archive,
    /// `\Drafts`, `\Junk`, `\Trash`, `\All` or `\Flagged`: offered, never
    /// preselected.
    Other,
}

/// Why pairing could not verify the account; each names no secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PairFailure {
    /// No verified TLS: the certificate did not verify, the server speaks no
    /// TLS, or offers no `STARTTLS`; the password was not sent.
    #[error("no verified TLS to the IMAP server ({0}); the password was not sent")]
    Tls(String),
    /// The server refused the login.
    #[error("the IMAP server refused the login")]
    Login,
    /// The server could not be reached, or a step did not finish.
    #[error("the IMAP server did not answer: {0}")]
    Unfinished(String),
}

/// Connects, logs in and lists the folders that can be read: a folder marked
/// `\Noselect` is not offered.
pub async fn verify(settings: &MailSettings) -> Result<Vec<ListedFolder>, PairFailure> {
    let mut imap = Imap::connect(settings).await.map_err(failure)?;
    let listed = imap.list().await.map_err(failure);
    imap.logout().await;
    let folders = listed?
        .into_iter()
        .filter(|(_, attributes)| !attributes.iter().any(|a| a == "\\NOSELECT"))
        .map(|(name, attributes)| ListedFolder {
            name,
            special: special(&attributes),
        })
        .collect::<Vec<_>>();
    tracing::info!(folders = folders.len(), "mail pairing verified");
    Ok(folders)
}

fn special(attributes: &[String]) -> Option<SpecialUse> {
    attributes.iter().find_map(|a| match a.as_str() {
        "\\SENT" => Some(SpecialUse::Sent),
        "\\ARCHIVE" => Some(SpecialUse::Archive),
        "\\DRAFTS" | "\\JUNK" | "\\TRASH" | "\\ALL" | "\\FLAGGED" => Some(SpecialUse::Other),
        _ => None,
    })
}

fn failure(e: ImapError) -> PairFailure {
    match e {
        ImapError::Tls(t) => PairFailure::Tls(t.to_string()),
        ImapError::NoStartTls => PairFailure::Tls(e.to_string()),
        ImapError::Login => PairFailure::Login,
        ImapError::Refused(_) => PairFailure::Unfinished("a step was refused".to_owned()),
        ImapError::Unfinished(_) => PairFailure::Unfinished("a step did not finish".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_special_uses_that_preselect() {
        let s = |a: &[&str]| special(&a.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>());
        assert_eq!(s(&["\\HASNOCHILDREN", "\\SENT"]), Some(SpecialUse::Sent));
        assert_eq!(s(&["\\ARCHIVE"]), Some(SpecialUse::Archive));
        assert_eq!(s(&["\\TRASH"]), Some(SpecialUse::Other));
        assert_eq!(s(&["\\HASNOCHILDREN"]), None);
    }

    #[test]
    fn a_failure_names_no_secret() {
        let e = failure(ImapError::Refused("NO [AUTH] for owner@example.org".into()));
        assert!(!e.to_string().contains("example.org"), "{e}");
        assert_eq!(
            failure(ImapError::Login).to_string(),
            "the IMAP server refused the login"
        );
    }
}
