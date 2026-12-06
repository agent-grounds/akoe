//! The version of a declared scope: a digest of the person's choices, so a
//! change to the declared scope judges mail selection again under the new
//! choices, and nothing else does (§FS-record.7.2, §AR-store.2).
//!
//! A mail thread stays selected while the scope version it was selected under
//! stands. The digest is FNV-1a over length-prefixed fields, written out by
//! hand, so neither a new release nor a new field with a default moves it.

use akoe_model::Scope;
use akoe_model::scope::{ChatSelection, LabelSelection, MailSelection, NetworkScope, ScopeVersion};

/// The version of a scope's choices: a digest of them, so a person's change to
/// the declared scope judges mail selection again and nothing else does
/// (§FS-record.7.2). Its name and the owner's identities are not choices.
pub(crate) fn version(scope: &Scope) -> ScopeVersion {
    let mut d = Digest::default();
    d.field(scope.start_date.map(|s| s.to_string()).as_deref());
    match &scope.network {
        NetworkScope::Mail(m) => {
            d.word("mail");
            d.list(&m.folders);
            d.field(m.sent.as_deref());
            d.field(m.archive.as_deref());
            d.word(match m.selection {
                MailSelection::Filtered => "filtered",
                MailSelection::AllDelivered => "all-delivered",
            });
            d.list(&m.excluded_senders);
            match &m.labels {
                LabelSelection::Any => d.word("any"),
                LabelSelection::NoRoom => d.word("none"),
                LabelSelection::Rooms(ls) => {
                    d.word("rooms");
                    d.list(ls);
                }
            }
        }
        NetworkScope::Chat(c) => {
            d.word("chat");
            match &c.selection {
                ChatSelection::Direct => d.word("direct"),
                ChatSelection::Rooms => d.word("rooms"),
                ChatSelection::Both => d.word("both"),
                ChatSelection::Named { direct, rooms } => {
                    d.word("named");
                    d.list(&direct.iter().map(ToString::to_string).collect::<Vec<_>>());
                    d.list(&rooms.iter().map(ToString::to_string).collect::<Vec<_>>());
                }
            }
            let modes: Vec<String> = c
                .rooms
                .iter()
                .map(|r| format!("{} {:?}", r.room, r.mode))
                .collect();
            d.list(&modes);
            d.list(
                &c.excluded
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
            );
            d.field(c.edit_window_days.map(|n| n.to_string()).as_deref());
        }
    }
    ScopeVersion(d.finish())
}

/// FNV-1a over length-prefixed fields: stable across builds and releases,
/// unlike the standard library's hasher.
struct Digest(u32);

impl Default for Digest {
    fn default() -> Self {
        Self(0x811c_9dc5)
    }
}

impl Digest {
    fn bytes(&mut self, b: &[u8]) {
        for byte in b {
            self.0 ^= u32::from(*byte);
            self.0 = self.0.wrapping_mul(0x0100_0193);
        }
    }
    fn word(&mut self, w: &str) {
        self.bytes(&u64::try_from(w.len()).unwrap_or(u64::MAX).to_le_bytes());
        self.bytes(w.as_bytes());
    }
    fn field(&mut self, f: Option<&str>) {
        match f {
            None => self.bytes(&[0]),
            Some(s) => {
                self.bytes(&[1]);
                self.word(s);
            }
        }
    }
    fn list(&mut self, items: &[String]) {
        self.bytes(&u64::try_from(items.len()).unwrap_or(u64::MAX).to_le_bytes());
        for i in items {
            self.word(i);
        }
    }
    fn finish(self) -> u32 {
        self.0.max(1)
    }
}
