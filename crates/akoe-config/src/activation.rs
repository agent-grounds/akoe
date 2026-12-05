//! The choices an activation offers, and recording the one the person
//! confirmed (§FS-record.7, §FS-record.7.2).
//!
//! A mail activation offers the filtered scope first, its start date filled in
//! 30 days back and shown as a real date, beside all delivered mail from the
//! beginning; each says what it leaves out, and nothing takes effect until the
//! person confirms one. `akoed` asks the person; this builds the words and
//! records the answer in the account.

use akoe_model::scope::{MailSelection, NetworkScope};
use akoe_model::{CalendarDate, PersonId, ProjectName, ProviderName, Scope};

use crate::account::Account;
use crate::scopes::Source;

/// How far before the activation the filtered scope's start date is filled
/// in, in days (§FS-record.7.2).
pub const FILTERED_START_DAYS: u16 = 30;

/// One mail scope an activation offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailOffer {
    /// The choice.
    pub selection: MailSelection,
    /// Its start date, if it has one.
    pub start_date: Option<CalendarDate>,
    /// The choice in the words the activation shows.
    pub describe: String,
    /// What it leaves out, in words.
    pub leaves_out: String,
}

/// The two mail scopes offered at an activation on `today`, the filtered one
/// first (§FS-record.7.2).
pub fn mail_offers(today: CalendarDate) -> [MailOffer; 2] {
    let start = today.days_before(FILTERED_START_DAYS);
    let since = start.map_or_else(|| "the start date".to_owned(), |d| d.to_string());
    [
        MailOffer {
            selection: MailSelection::Filtered,
            start_date: start,
            describe: MailSelection::Filtered.describe(start),
            leaves_out: format!(
                "a first Bcc-only invoice from someone you never wrote to, list and bulk mail \
                 from strangers, and threads with nothing on or after {since}"
            ),
        },
        MailOffer {
            selection: MailSelection::AllDelivered,
            start_date: None,
            describe: MailSelection::AllDelivered.describe(None),
            leaves_out: "nothing delivered to the folders it reads".to_owned(),
        },
    ]
}

impl Account {
    /// Records what `akoe pair` verified and the scope the person confirmed:
    /// the identity, and the scope replacing the one of its name, which keeps
    /// its provider name, since that is permanent (§FS-interfaces.1.2), or
    /// added under `provider`. A chat scope's room modes join the account's
    /// attention (§FS-record.7.1).
    pub fn activate(
        &mut self,
        identity: PersonId,
        provider: ProviderName,
        project: Option<ProjectName>,
        mut scope: Scope,
    ) {
        self.identity = Some(identity);
        if let NetworkScope::Chat(c) = &scope.network {
            for r in &c.rooms {
                match self.attention.iter_mut().find(|a| a.room == r.room) {
                    Some(a) => a.mode = r.mode,
                    None => self.attention.push(r.clone()),
                }
            }
            self.attention.sort_by_key(|r| r.room.to_string());
        }
        if let NetworkScope::Chat(c) = &mut scope.network {
            c.rooms.clone_from(&self.attention);
        }
        scope.version = crate::version::version(&scope);
        match self.sources.iter_mut().find(|s| s.scope.name == scope.name) {
            Some(s) => {
                s.scope = scope;
                s.project = project;
            }
            None => self.sources.push(Source {
                provider,
                project,
                scope,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_activation_of_2026_12_05() {
        // §FS-record.7.2's first example: offered on 2026-12-05, the filtered scope from 2026-11-05.
        let [filtered, all] = mail_offers("2026-12-05".parse().unwrap());
        assert_eq!(filtered.start_date, Some("2026-11-05".parse().unwrap()));
        assert_eq!(
            filtered.describe,
            "from 2026-11-05: mail from people you have written to, plus mail to you that is not \
             list or bulk mail"
        );
        assert!(filtered.leaves_out.contains("Bcc-only invoice"));
        assert!(
            filtered
                .leaves_out
                .contains("list and bulk mail from strangers")
        );
        assert!(filtered.leaves_out.ends_with("on or after 2026-11-05"));
        // Its second example: all delivered mail, as `akoe config show` reports it.
        assert_eq!(all.selection, MailSelection::AllDelivered);
        assert_eq!(all.describe, "all delivered mail, from the beginning");
        assert_eq!(all.start_date, None);
    }
}
