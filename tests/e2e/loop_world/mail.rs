//! The mail the loop world's servers carry: a correspondent's mail delivered
//! to the owner's INBOX, which the next refresh reads (§FS-loop.2), and the
//! owner's own mail filed in Sent from another client (§FS-record.6.1). Each
//! subject and text is kept as content the daemon's log must never carry
//! (§FS-privacy.2.3).

use akoe_testkit::Mail;

use super::{OWNER, SUPPLIER, World};

impl World {
    /// Delivers the supplier's mail `id` to INBOX at `at`, saying `text`,
    /// answering `parent` where given.
    pub fn deliver(&mut self, id: &str, subject: &str, text: &str, parent: Option<&str>, at: &str) {
        self.deliver_from(SUPPLIER, id, subject, text, parent, at);
    }

    /// Delivers `from`'s mail `id` to the owner, as [`World::deliver`].
    pub fn deliver_from(
        &mut self,
        from: &str,
        id: &str,
        subject: &str,
        text: &str,
        parent: Option<&str>,
        at: &str,
    ) {
        let mut mail = Mail::new()
            .id(id)
            .from(from)
            .to(OWNER)
            .subject(subject)
            .date(&rfc2822(at))
            .text(text);
        if let Some(p) = parent {
            mail = mail.in_reply_to(p).references(p);
        }
        self.peers.imap.deliver("INBOX", mail.build(), at);
        self.words.extend([subject.to_owned(), text.to_owned()]);
    }

    /// Files the owner's mail `id`, sent to the supplier from another client
    /// such as the phone, in Sent at `at`, answering `parent` (§FS-record.6.1).
    pub fn file_sent(&mut self, id: &str, subject: &str, text: &str, parent: &str, at: &str) {
        let mail = Mail::new()
            .id(id)
            .from(OWNER)
            .to(SUPPLIER)
            .subject(subject)
            .date(&rfc2822(at))
            .in_reply_to(parent)
            .references(parent)
            .text(text);
        self.peers.imap.deliver("Sent", mail.build(), at);
        self.words.extend([subject.to_owned(), text.to_owned()]);
    }
}

/// `2026-12-01T09:00:00Z` as a mail's `Date`, `01 Dec 2026 09:00:00 +0000`,
/// which leaves out the optional day of the week.
pub fn rfc2822(at: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (date, clock) = at
        .trim_end_matches('Z')
        .split_once('T')
        .expect("an RFC 3339 time");
    let mut ymd = date.split('-');
    let (y, m, d) = (
        ymd.next().unwrap(),
        ymd.next().unwrap(),
        ymd.next().unwrap(),
    );
    let month = MONTHS[m.parse::<usize>().unwrap() - 1];
    format!("{d} {month} {y} {clock} +0000")
}

/// The time `secs` whole seconds from now, in RFC 3339, for a mail that
/// arrives after something Akoe did at the real clock.
pub fn from_now(secs: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    akoe_model::Timestamp::from_unix_nanos(i128::from(now + secs) * 1_000_000_000)
        .unwrap()
        .to_string()
}
