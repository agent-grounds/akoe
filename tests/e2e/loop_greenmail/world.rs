//! The loop world on GreenMail: `mail-me` paired to a fresh container,
//! the pinned ephor driving it, and the people around it, the supplier's
//! server delivering over SMTP and the owner's phone, a second IMAP client,
//! filing what it sent in Sent (§FS-loop.2, §FS-record.6.1). Where either
//! layer cannot run, there is no world, and the line that says why.
//!
//! Akoe orders a mail thread by when the server received each message, which
//! GreenMail stamps to the second, and places its own reply by its `Date`;
//! so after each message reaches the server the world waits for the wall
//! clock's next second, and a thread's order never rests on how fast a step
//! ran.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use akoe_testkit::Mail;
use serde_json::Value;

use crate::greenmail::{GreenMail, OWNER_SECRET, SUPPLIER};
use crate::loop_pin;
use crate::loop_world::{MailAt, OWNER, Options, SECRET, World, from_now, rfc2822};
use crate::plain::{Plain, deliver};

/// The switch that runs the network layer.
pub(super) const NETWORK_ENV: &str = "AKOE_NETWORK_TESTS";

/// The supplier's thread in ephor's feed.
pub(super) const ROW: &str = "mail-me:k1";

/// The loop world with `mail-me` on a GreenMail container. Dropped, the
/// world goes first, then the container.
pub(super) struct OnGreenMail {
    pub(super) w: World,
    g: GreenMail,
    _certs: tempfile::TempDir,
}

/// Whether the network layer runs; where not, says `test` is skipped.
fn network(test: &str) -> bool {
    let on = std::env::var(NETWORK_ENV).is_ok_and(|v| v == "1");
    if !on {
        akoe_testkit::skip::say(format_args!(
            "skipped {test}: the network layer runs with {NETWORK_ENV}=1"
        ));
    }
    on
}

/// The world on a fresh container holding the owner's Archive and Sent, as
/// another client of the owner's made them; none, saying why, where either
/// layer cannot run.
pub(super) fn on_greenmail(test: &str) -> Option<OnGreenMail> {
    if !network(test) {
        return None;
    }
    let ephor = loop_pin::ephor(test)?;
    let certs = tempfile::Builder::new()
        .prefix("akoe-loop-gm")
        .tempdir()
        .unwrap();
    let g = GreenMail::start(certs.path());
    let mut owner = Plain::login(g.imap, OWNER, OWNER_SECRET);
    owner.run("CREATE Archive");
    owner.run("CREATE Sent");
    owner.logout();
    assert_eq!(SECRET, OWNER_SECRET, "mail-me logs in as GreenMail's owner");
    let mail = MailAt {
        imap: g.imaps,
        smtp: g.smtps,
        ca: std::fs::read_to_string(&g.ca).unwrap(),
    };
    let options = Options {
        mail: Some(mail),
        ..Options::default()
    };
    let w = World::with(ephor, options);
    Some(OnGreenMail {
        w,
        g,
        _certs: certs,
    })
}

/// Waits until the wall clock is past the second it reads now, so whatever
/// is stamped next is stamped later than everything before.
pub(super) fn next_second() {
    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let this = now();
    while now() == this {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Mail `id` from `from` to `to`, dated now, answering the last of `thread`
/// and referencing all of it.
fn mail(id: &str, from: &str, to: &str, subject: &str, text: &str, thread: &[&str]) -> Mail {
    let mut mail = Mail::new()
        .id(id)
        .from(from)
        .to(to)
        .subject(subject)
        .date(&rfc2822(&from_now(0)))
        .text(text);
    if let Some(parent) = thread.last() {
        mail = mail.in_reply_to(parent).references(&thread.join(" "));
    }
    mail
}

impl OnGreenMail {
    /// A session of `user`'s on the container's plain IMAP port.
    fn session(&self, user: &str) -> Plain {
        let password = if user == OWNER {
            OWNER_SECRET
        } else {
            SUPPLIER.1
        };
        Plain::login(self.g.imap, user, password)
    }

    /// How many messages `user`'s `folder` holds.
    pub(super) fn count(&self, user: &str, folder: &str) -> usize {
        let mut s = self.session(user);
        let n = s.count(folder);
        s.logout();
        n
    }

    /// The `Message-ID` of every message in `user`'s `folder`, in order.
    pub(super) fn ids(&self, user: &str, folder: &str) -> Vec<String> {
        let mut s = self.session(user);
        if s.count(folder) == 0 {
            s.logout();
            return Vec::new();
        }
        s.run(&format!("EXAMINE {folder}"));
        let fetched = s.run("FETCH 1:* (BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])");
        s.logout();
        fetched
            .lines()
            .filter(|l| l.to_ascii_lowercase().starts_with("message-id:"))
            .map(|l| l["message-id:".len()..].trim().to_owned())
            .collect()
    }

    /// The supplier's server delivers mail `id` to the owner over SMTP,
    /// answering the last of `thread`.
    pub(super) fn supplier_writes(&mut self, id: &str, subject: &str, text: &str, thread: &[&str]) {
        let raw = mail(id, SUPPLIER.0, OWNER, subject, text, thread).build();
        deliver(
            self.g.smtp,
            SUPPLIER.0,
            OWNER,
            &String::from_utf8(raw).unwrap(),
        );
        self.stamped(&[subject, text]);
    }

    /// The owner's phone, another IMAP client, files the owner's mail `id`
    /// to the supplier in Sent with `APPEND`, as a phone files what it sent.
    pub(super) fn phone_files(&mut self, id: &str, subject: &str, text: &str, thread: &[&str]) {
        let raw = mail(id, OWNER, SUPPLIER.0, subject, text, thread).build();
        let raw = String::from_utf8(raw).unwrap();
        let mut phone = self.session(OWNER);
        // A literal GreenMail takes without a continuation (RFC 7888).
        let offered = phone.run("CAPABILITY");
        assert!(offered.contains("LITERAL+"), "{offered}");
        phone.run(&format!("APPEND Sent (\\Seen) {{{}+}}\r\n{raw}", raw.len()));
        phone.logout();
        self.stamped(&[subject, text]);
    }

    /// Remembers `words` as content the daemon's log must never carry, and
    /// waits for the next second, so the server stamps nothing else in this
    /// one.
    fn stamped(&mut self, words: &[&str]) {
        for w in words {
            self.w.content(w);
        }
        next_second();
    }

    /// Waits up to ten seconds until `user`'s `folder` holds `n` messages.
    pub(super) fn holds(&self, user: &str, folder: &str, n: usize) {
        let what = format!("{n} in {user}'s {folder}");
        self.w.eventually(&what, || self.count(user, folder) >= n);
        assert_eq!(self.count(user, folder), n, "{what}");
    }

    /// The row's thread as ephor's feed shows it.
    pub(super) fn thread(&self) -> Value {
        self.w.listed(ROW)["raw"]["threads"][0].clone()
    }

    /// The thread's messages as (mine, text) pairs, the text's line endings
    /// left out.
    pub(super) fn messages(&self) -> Vec<(bool, String)> {
        self.thread()["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let text = m["text"].as_str().unwrap().trim_end().to_owned();
                (m["mine"] == true, text)
            })
            .collect()
    }

    /// Whether ephor shows the row waiting on the owner.
    pub(super) fn waiting(&self) -> bool {
        self.w.listed(ROW)["needs_response"] == true
    }
}
