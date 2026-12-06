//! One stored message as the read methods answer it, its words, files and
//! reactions where the network observes them (§AR-forge.2); [`super::answer`]
//! puts these views together into a unit.

use std::collections::BTreeMap;

use akoe_model::message::{Attachments, ObservedMessage};
use akoe_rpc::views::{MessageView, ReactionView};
use akoe_store::MemberRecord;

use super::answer::Answering;
use super::title;

/// One message's view: the newest words, a deletion's text in place of them,
/// files and reactions only where the network observes them (§AR-forge.2).
pub(super) fn message(
    a: &Answering<'_>,
    m: &MemberRecord,
    body: Option<&ObservedMessage>,
) -> MessageView {
    let deleted = m.tombstone.is_some();
    let text = match (&m.tombstone, body) {
        (Some(t), _) => title::deleted(t.deletion_text.as_deref()),
        (None, Some(b)) => b.words.clone().unwrap_or_default(),
        (None, None) => m.words.clone().unwrap_or_default(),
    };
    let files = body.map_or(&m.attachments, |b| &b.attachments);
    let attachments = match (a.facts.observes_attachments, deleted, files) {
        (false, _, _) => None,
        (true, true, _) => Some(Vec::new()),
        (true, false, Attachments::Known(v)) => Some(v.clone()),
        (true, false, Attachments::Unknown) => None,
    };
    let reactions = a.facts.reports_reactions.then(|| {
        let mut by: BTreeMap<&str, ReactionView> = BTreeMap::new();
        for r in &m.reactions {
            let e = by.entry(&r.emoji).or_insert_with(|| ReactionView {
                emoji: r.emoji.clone(),
                users: Vec::new(),
                mine: false,
            });
            e.users.push(r.person.clone());
            e.mine |= r.mine;
        }
        by.into_values().collect()
    });
    MessageView {
        author: m.author.clone(),
        author_name: m.author_name.clone(),
        mine: m.mine,
        when: m.sent_at,
        text,
        attachments,
        reactions,
        task: m.task,
        revision: m.revision,
        edited: m.revision >= 2,
        deleted,
        operation: a.provenance.then_some(m.operation).flatten(),
        as_project: if a.provenance {
            m.project.clone()
        } else {
            None
        },
    }
}
