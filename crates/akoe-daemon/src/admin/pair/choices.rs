//! A mail activation's choices, each saying what it leaves out: the folders
//! to read, the Sent folder, the archive folder settle moves threads into,
//! and the filtered scope offered first beside all delivered mail
//! (§FS-record.7, §FS-record.7.2, §AR-rpc.2).
//!
//! Sent and the archive folder are each a folder of their own, never among
//! the folders read (§FS-record.7.3), so each is offered from what the
//! folders chosen leave. A scope paired again keeps its choices preselected,
//! and a start date once confirmed is offered unchanged: it never moves
//! (§FS-record.7). Otherwise INBOX is preselected to read, and the folders
//! the server marks `\Sent` and `\Archive`, or so named, for the other two.

use akoe_config::activation::mail_offers;
use akoe_model::scope::{MailScope, MailSelection, NetworkScope};
use akoe_model::{CalendarDate, Scope};
use akoe_net_mail::pairing::{ListedFolder, SpecialUse};
use akoe_rpc::RpcError;
use akoe_rpc::answer_admin::{Choice, ChoiceOption, PairProgress, PairReply};

use super::{off_script, refused};
use crate::server::PairIo;

/// The option that names no folder.
pub(super) const NONE: &str = "(none)";

/// What the person chose, before the confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Picked {
    /// The mail scope.
    pub scope: MailScope,
    /// Its start date.
    pub start_date: Option<CalendarDate>,
    /// What the choices leave out, in words.
    pub leaves_out: Vec<String>,
}

/// One mail scope offered.
#[derive(Debug, Clone)]
struct Offer {
    id: &'static str,
    selection: MailSelection,
    start_date: Option<CalendarDate>,
    describe: String,
    leaves_out: String,
}

/// Asks each choice in turn; `existing` is the scope paired before, if any.
pub(super) async fn ask(
    io: &mut PairIo<'_>,
    listed: &[ListedFolder],
    existing: Option<&Scope>,
    today: CalendarDate,
) -> Result<Picked, RpcError> {
    let old = existing.and_then(|s| match &s.network {
        NetworkScope::Mail(m) => Some(m),
        NetworkScope::Chat(_) => None,
    });
    let folders = choose(io, folders(listed, old)).await?;
    let sent = folder(choose(io, sent(listed, &folders, old)).await?);
    let archive = folder(choose(io, archive(listed, &folders, sent.as_deref(), old)).await?);
    let offers = offers(existing, today);
    let chosen = choose(io, scopes(&offers, existing)).await?;
    let offer = offers
        .into_iter()
        .find(|o| chosen.iter().any(|c| c == o.id))
        .ok_or_else(off_script)?;
    let mut leaves_out = vec![offer.leaves_out];
    let unread: Vec<&str> = listed
        .iter()
        .map(|f| f.name.as_str())
        .filter(|n| !folders.iter().any(|f| f == n) && Some(*n) != sent.as_deref())
        .filter(|n| Some(*n) != archive.as_deref())
        .collect();
    if !unread.is_empty() {
        leaves_out.push(format!("the folders not read: {}", unread.join(", ")));
    }
    if sent.is_none() {
        leaves_out.push(NO_SENT.to_owned());
    }
    if archive.is_none() {
        leaves_out.push(NO_ARCHIVE.to_owned());
    }
    Ok(Picked {
        scope: MailScope {
            folders,
            sent,
            archive,
            selection: offer.selection,
            excluded_senders: old.map(|m| m.excluded_senders.clone()).unwrap_or_default(),
            labels: old.map(|m| m.labels.clone()).unwrap_or_default(),
        },
        start_date: offer.start_date,
        leaves_out,
    })
}

const NO_SENT: &str = "your own messages in Sent: a thread shows only what others wrote, and \
                       the filtered scope knows nobody you have written to";
const NO_ARCHIVE: &str = "settle: with no archive folder the account refuses it";

fn option(id: &str, label: &str, leaves_out: Option<&str>, preselected: bool) -> ChoiceOption {
    ChoiceOption {
        id: id.to_owned(),
        label: label.to_owned(),
        leaves_out: leaves_out.map(str::to_owned),
        preselected,
    }
}

fn folders(listed: &[ListedFolder], old: Option<&MailScope>) -> Choice {
    let kept = |n: &str| old.is_some_and(|m| m.folders.iter().any(|f| f == n));
    let any_kept = listed.iter().any(|f| kept(&f.name));
    let options = listed
        .iter()
        .map(|f| {
            let pre = if any_kept {
                kept(&f.name)
            } else {
                f.name.eq_ignore_ascii_case("INBOX")
            };
            option(&f.name, &f.name, None, pre)
        })
        .collect();
    Choice {
        topic: "the folders to read".to_owned(),
        options,
        multiple: true,
    }
}

/// A single choice of one folder among those not read, or none.
fn one_folder(
    topic: &str,
    candidates: Vec<&ListedFolder>,
    kept: Option<&str>,
    special: SpecialUse,
    named: &str,
    none: &str,
) -> Choice {
    let pick = kept
        .filter(|k| candidates.iter().any(|f| f.name == *k))
        .map(str::to_owned)
        .or_else(|| {
            let by_use = candidates.iter().find(|f| f.special == Some(special));
            let by_name = || {
                candidates
                    .iter()
                    .find(|f| f.name.eq_ignore_ascii_case(named))
            };
            by_use.or_else(by_name).map(|f| f.name.clone())
        });
    let mut options: Vec<ChoiceOption> = candidates
        .iter()
        .map(|f| option(&f.name, &f.name, None, pick.as_deref() == Some(&f.name)))
        .collect();
    options.push(option(NONE, "none", Some(none), pick.is_none()));
    Choice {
        topic: topic.to_owned(),
        options,
        multiple: false,
    }
}

fn sent(listed: &[ListedFolder], read: &[String], old: Option<&MailScope>) -> Choice {
    let candidates = listed.iter().filter(|f| !read.contains(&f.name)).collect();
    let kept = old.and_then(|m| m.sent.as_deref());
    one_folder(
        "the Sent folder",
        candidates,
        kept,
        SpecialUse::Sent,
        "Sent",
        NO_SENT,
    )
}

fn archive(
    listed: &[ListedFolder],
    read: &[String],
    sent: Option<&str>,
    old: Option<&MailScope>,
) -> Choice {
    let candidates = listed
        .iter()
        .filter(|f| !read.contains(&f.name) && Some(f.name.as_str()) != sent)
        .collect();
    let kept = old.and_then(|m| m.archive.as_deref());
    let topic = "the archive folder settle moves threads into";
    one_folder(
        topic,
        candidates,
        kept,
        SpecialUse::Archive,
        "Archive",
        NO_ARCHIVE,
    )
}

/// The two mail scopes: the filtered one first, its start date 30 days back
/// unless the scope paired before already fixed one (§FS-record.7.2).
fn offers(existing: Option<&Scope>, today: CalendarDate) -> [Offer; 2] {
    let [filtered, all] = mail_offers(today);
    let old = existing.and_then(|s| match &s.network {
        NetworkScope::Mail(m) => Some((m.selection, s.start_date)),
        NetworkScope::Chat(_) => None,
    });
    let mut f = Offer {
        id: "filtered",
        selection: filtered.selection,
        start_date: filtered.start_date,
        describe: filtered.describe,
        leaves_out: filtered.leaves_out,
    };
    if let (Some((MailSelection::Filtered, Some(d))), Some(fresh)) = (old, filtered.start_date) {
        f.leaves_out = f.leaves_out.replace(&fresh.to_string(), &d.to_string());
        f.describe = MailSelection::Filtered.describe(Some(d));
        f.start_date = Some(d);
    }
    let mut a = Offer {
        id: "all-delivered",
        selection: all.selection,
        start_date: all.start_date,
        describe: all.describe,
        leaves_out: all.leaves_out,
    };
    if let Some((MailSelection::AllDelivered, Some(d))) = old {
        a.describe = MailSelection::AllDelivered.describe(Some(d));
        a.start_date = Some(d);
    }
    [f, a]
}

fn scopes(offers: &[Offer; 2], existing: Option<&Scope>) -> Choice {
    let was = existing.and_then(|s| match &s.network {
        NetworkScope::Mail(m) => Some(m.selection),
        NetworkScope::Chat(_) => None,
    });
    let pre = was.unwrap_or(MailSelection::Filtered);
    Choice {
        topic: "the mail scope".to_owned(),
        options: offers
            .iter()
            .map(|o| option(o.id, &o.describe, Some(&o.leaves_out), o.selection == pre))
            .collect(),
        multiple: false,
    }
}

/// The one folder a single choice named, or none.
fn folder(ids: Vec<String>) -> Option<String> {
    ids.into_iter().next().filter(|id| id != NONE)
}

/// Offers `choice` and checks the answer names its options: at least one,
/// and one alone where only one may be chosen.
async fn choose(io: &mut PairIo<'_>, choice: Choice) -> Result<Vec<String>, RpcError> {
    let offered: Vec<String> = choice.options.iter().map(|o| o.id.clone()).collect();
    let (topic, multiple) = (choice.topic.clone(), choice.multiple);
    let PairReply::Chosen { mut ids } = io.ask(PairProgress::Choice(choice)).await? else {
        return Err(off_script());
    };
    let mut seen = Vec::new();
    ids.retain(|i| {
        !seen.contains(i) && {
            seen.push(i.clone());
            true
        }
    });
    let fits =
        !ids.is_empty() && (multiple || ids.len() == 1) && ids.iter().all(|i| offered.contains(i));
    if fits {
        Ok(ids)
    } else {
        Err(refused(format!(
            "the answer to {topic} names none of its options; nothing written"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(names: &[(&str, Option<SpecialUse>)]) -> Vec<ListedFolder> {
        names
            .iter()
            .map(|(n, s)| ListedFolder {
                name: (*n).to_owned(),
                special: *s,
            })
            .collect()
    }

    fn preselected(c: &Choice) -> Vec<&str> {
        c.options
            .iter()
            .filter(|o| o.preselected)
            .map(|o| o.id.as_str())
            .collect()
    }

    #[test]
    fn inbox_to_read_and_the_marked_folders_for_sent_and_archive() {
        let l = listed(&[
            ("INBOX", None),
            ("Sent Items", Some(SpecialUse::Sent)),
            ("Archive", None),
            ("Junk", Some(SpecialUse::Other)),
        ]);
        let f = folders(&l, None);
        assert_eq!(preselected(&f), ["INBOX"]);
        let read = vec!["INBOX".to_owned()];
        let s = sent(&l, &read, None);
        assert_eq!(preselected(&s), ["Sent Items"]);
        assert!(
            s.options.iter().all(|o| o.id != "INBOX"),
            "never among the read"
        );
        let a = archive(&l, &read, Some("Sent Items"), None);
        assert_eq!(preselected(&a), ["Archive"]);
        assert!(a.options.iter().all(|o| o.id != "Sent Items"));
        let none = a.options.last().unwrap();
        assert_eq!(none.id, NONE);
        assert_eq!(none.leaves_out.as_deref(), Some(NO_ARCHIVE));
    }

    #[test]
    fn a_start_date_once_confirmed_is_offered_unchanged() {
        // §FS-record.7: a start date never moves.
        let today: CalendarDate = "2026-12-05".parse().unwrap();
        let fresh = offers(None, today);
        assert_eq!(fresh[0].start_date, Some("2026-11-05".parse().unwrap()));
        let before = Scope {
            name: "all".parse().unwrap(),
            version: Default::default(),
            start_date: Some("2026-06-01".parse().unwrap()),
            owner: vec![],
            network: NetworkScope::Mail(MailScope {
                folders: vec!["INBOX".into()],
                sent: None,
                archive: None,
                selection: MailSelection::Filtered,
                excluded_senders: vec![],
                labels: Default::default(),
            }),
        };
        let again = offers(Some(&before), today);
        assert_eq!(again[0].start_date, Some("2026-06-01".parse().unwrap()));
        assert!(again[0].describe.starts_with("from 2026-06-01:"));
        assert!(again[0].leaves_out.ends_with("on or after 2026-06-01"));
        assert_eq!(again[1].start_date, None);
        assert_eq!(preselected(&scopes(&again, Some(&before))), ["filtered"]);
    }
}
