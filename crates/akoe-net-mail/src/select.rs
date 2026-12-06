//! Whether a message selects its thread, judged from its headers alone
//! (§AR-networks.4 step 4, §FS-record.7.2, §FS-record.7.1).
//!
//! In the filtered scope a message selects when its `From` is someone the
//! owner has written to, when it is list or bulk mail whose `List-Post`
//! address the owner has written to, or when it is mail To or Cc the owner
//! with no list or bulk header; with all delivered mail every message does.
//! Either way a message sent by one of the owner's identities selects, and a
//! message from an excluded sender never does. Whether the message's
//! `INTERNALDATE` is on or after the start date is the listing's test, made
//! by the caller.

use std::collections::BTreeSet;

use akoe_model::mail::MailIndexRow;
use akoe_model::scope::{MailScope, MailSelection};

/// The scope's selection, with the addresses it reads.
#[derive(Debug, Clone)]
pub(crate) struct Filter {
    selection: MailSelection,
    owner: BTreeSet<String>,
    written_to: BTreeSet<String>,
    excluded: BTreeSet<String>,
}

impl Filter {
    /// The filter of `scope`, for an owner with `owner`'s identities, who has
    /// written to `written_to`.
    pub(crate) fn new(scope: &MailScope, owner: &[String], written_to: BTreeSet<String>) -> Self {
        Self {
            selection: scope.selection,
            owner: owner.iter().map(|o| o.to_lowercase()).collect(),
            written_to: written_to.iter().map(|w| w.to_lowercase()).collect(),
            excluded: scope
                .excluded_senders
                .iter()
                .map(|e| e.to_lowercase())
                .collect(),
        }
    }

    /// Whether the message was sent by one of the owner's identities.
    pub(crate) fn by_owner(&self, row: &MailIndexRow) -> bool {
        row.headers.from.iter().any(|f| self.owner.contains(f))
    }

    /// Whether the message selects its thread.
    pub(crate) fn selects(&self, row: &MailIndexRow) -> bool {
        let from = &row.headers.from;
        if from.iter().any(|f| self.excluded.contains(f)) {
            return false;
        }
        if self.by_owner(row) {
            return true;
        }
        match self.selection {
            MailSelection::AllDelivered => true,
            MailSelection::Filtered => {
                let written = from.iter().any(|f| self.written_to.contains(f))
                    || row
                        .list_post
                        .as_ref()
                        .is_some_and(|l| self.written_to.contains(l));
                let to_owner = row
                    .headers
                    .to
                    .iter()
                    .chain(&row.headers.cc)
                    .any(|a| self.owner.contains(a));
                written || (to_owner && !row.bulk)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::mail::{MailHeaders, MailLocation};
    use akoe_model::scope::LabelSelection;

    fn row(from: &str, to: &[&str], bulk: bool, list_post: Option<&str>) -> MailIndexRow {
        MailIndexRow {
            location: MailLocation {
                folder: "INBOX".into(),
                uidvalidity: 1,
                uid: 1,
            },
            headers: MailHeaders {
                from: vec![from.into()],
                to: to.iter().map(|t| (*t).to_owned()).collect(),
                ..MailHeaders::default()
            },
            bcc: vec![],
            date: None,
            internal_date: "2026-11-10T09:00:00Z".parse().unwrap(),
            size: 100,
            flags: vec![],
            bulk,
            list_post: list_post.map(str::to_owned),
        }
    }

    fn filter(selection: MailSelection) -> Filter {
        let scope = MailScope {
            folders: vec!["INBOX".into()],
            sent: Some("Sent".into()),
            archive: None,
            selection,
            excluded_senders: vec!["bot@example.com".into()],
            labels: LabelSelection::Any,
        };
        let written = BTreeSet::from(["bo@example.org".to_owned(), "list@example.org".to_owned()]);
        Filter::new(&scope, &["owner@example.org".to_owned()], written)
    }

    #[test]
    fn the_filtered_scope_reads_written_to_and_unlisted_mail_to_the_owner() {
        // §FS-record.7.2: a newsletter with List-Id is left out; a list the owner wrote to is not.
        let f = filter(MailSelection::Filtered);
        let me = ["owner@example.org"];
        assert!(f.selects(&row("bo@example.org", &[], true, None)));
        assert!(f.selects(&row("ana@example.org", &me, false, None)));
        assert!(!f.selects(&row("news@example.com", &me, true, None)));
        assert!(f.selects(&row("cy@example.com", &[], true, Some("list@example.org"))));
        assert!(!f.selects(&row("cy@example.com", &["other@example.org"], false, None)));
        assert!(f.selects(&row("owner@example.org", &["ana@example.org"], false, None)));
        assert!(!f.selects(&row("bot@example.com", &me, false, None)));
    }

    #[test]
    fn all_delivered_mail_selects_all_but_the_excluded() {
        let f = filter(MailSelection::AllDelivered);
        assert!(f.selects(&row("news@example.com", &[], true, None)));
        assert!(!f.selects(&row("bot@example.com", &[], false, None)));
    }
}
