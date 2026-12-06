//! The shared conformance kit run against the mail adapter, with
//! `akoe-testkit`'s IMAP and SMTP peers as its scripted peer (§AR-testing.3).
//!
//! The peer counts a submission for every message whose final `.` reached the
//! SMTP peer, which for SMTP is the first point any byte of it is taken: a
//! break before the final `.` leaves the server nothing to deliver, so the
//! exchange has no "transfer" point and the peer does not script one
//! (§AR-networks.2). What a contact or another client could see is read from
//! the IMAP log, leaving out a settle's own connections, whose `SELECT` and
//! move are meant to show (§FS-interfaces.3.3); a flag a settle sets counts.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use akoe_model::payload::{Payload, SendPayload};
use akoe_model::scope::MailSelection;
use akoe_model::{ConversationKey, NativeId, OperationNumber, PersonId, Scope, Timestamp};
use akoe_net::cache::ReadCache;
use akoe_net::conformance::{ScriptedPeer, SendFault, SendPlay};
use akoe_net::facts::NetworkFacts;
use akoe_net::observation::RoomFact;
use akoe_net::send::{Admitted, FollowUpKind};
use akoe_net::{Adapter, AdapterSet, Settle, Settler, ThreadRef};
use akoe_net_fake::MemoryCache;
use akoe_net_mail::MailAdapter;
use akoe_testkit::smtp::{Reaction, SmtpFault, Step};
use akoe_testkit::{CommandLog, Mail};
use async_trait::async_trait;
use time::format_description::well_known::Rfc2822;

use crate::common::{OWNER, World, scope};

/// The IMAP connections each settle opened, as ranges of connection numbers.
type SettleConnections = Arc<Mutex<Vec<(u64, u64)>>>;

/// The mail account's peers, steered for the kit.
pub struct MailPeer {
    world: Arc<World>,
    next: u32,
    settles: SettleConnections,
}

impl MailPeer {
    /// Peers on implicit TLS with `INBOX`, `Archive` and `Sent`.
    pub async fn new() -> Self {
        Self {
            world: Arc::new(World::new().await),
            next: 0,
            settles: Arc::default(),
        }
    }

    fn adapter_with(&self, archive: bool) -> AdapterSet {
        let mut settings = self.world.settings();
        // The silence fault ends on the adapter's own timeout.
        settings.timeout = Duration::from_secs(2);
        if !archive {
            settings.folders.archives.clear();
        }
        let mut set = MailAdapter::new(settings).into_set();
        if let Some(inner) = set.settler.take() {
            set.settler = Some(Box::new(Watched {
                inner,
                world: Arc::clone(&self.world),
                settles: Arc::clone(&self.settles),
            }));
        }
        set
    }

    /// A fresh synthetic `Message-ID`.
    fn id(&mut self) -> String {
        self.next += 1;
        format!("<kit{}@example.org>", self.next)
    }

    /// Delivers a message from Ana into `INBOX` at `at`, threaded under
    /// `parents`, and returns its id.
    fn deliver_at(&mut self, at: &str, parents: &[NativeId]) -> NativeId {
        let id = self.id();
        let stamp: Timestamp = at.parse().expect("a valid time");
        let mut mail = Mail::new()
            .id(&id)
            .from("Ana <ana@example.org>")
            .to(OWNER)
            .subject("Crates for Friday")
            .date(&stamp.get().format(&Rfc2822).expect("an RFC 2822 date"))
            .text("Ten crates, as before.");
        if let Some(last) = parents.last() {
            let refs: Vec<&str> = parents.iter().map(NativeId::as_str).collect();
            mail = mail.in_reply_to(last.as_str()).references(&refs.join(" "));
        }
        self.world.imap.deliver("INBOX", mail.build(), at);
        id.parse().expect("a valid message id")
    }

    fn fault(&self, at: Step, reaction: Reaction) {
        self.world.smtp.fault(SmtpFault::new(at, reaction));
    }
}

/// The settler, noting the connections each settle opened at the IMAP peer.
struct Watched {
    inner: Box<dyn Settler>,
    world: Arc<World>,
    settles: SettleConnections,
}

impl Adapter for Watched {
    fn facts(&self) -> NetworkFacts {
        self.inner.facts()
    }
}

#[async_trait]
impl Settler for Watched {
    async fn settle(&mut self, thread: &ThreadRef) -> Settle {
        let before = last_connection(&self.world.log());
        let settled = self.inner.settle(thread).await;
        let after = last_connection(&self.world.log());
        self.settles
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((before + 1, after));
        settled
    }
}

fn last_connection(log: &CommandLog) -> u64 {
    log.0.iter().map(|l| l.connection).max().unwrap_or(0)
}

/// Whether an IMAP command shows to the owner's other clients: it opens a
/// folder read-write, sets a flag, expunges, adds, moves or copies a message,
/// or fetches one in a way that marks it read (§FS-record.5).
fn visible(line: &str, settling: bool) -> bool {
    let u = line.to_ascii_uppercase();
    let any = |words: &[&str]| words.iter().any(|w| u.starts_with(w));
    if any(&["STORE", "UID STORE"]) {
        return true;
    }
    if settling {
        return false;
    }
    any(&[
        "SELECT",
        "EXPUNGE",
        "UID EXPUNGE",
        "APPEND",
        "MOVE",
        "UID MOVE",
        "COPY",
        "UID COPY",
    ]) || akoe_testkit::imap::fetch_marks_seen(line)
}

impl ScriptedPeer for MailPeer {
    fn adapter(&mut self) -> AdapterSet {
        self.adapter_with(true)
    }

    fn visible_acts(&self) -> Vec<String> {
        let settles = self.settles.lock().unwrap_or_else(|e| e.into_inner());
        let settling = |c: u64| settles.iter().any(|(a, b)| (*a..=*b).contains(&c));
        self.world
            .log()
            .0
            .iter()
            .filter(|l| visible(&l.line, settling(l.connection)))
            .map(|l| format!("{} on connection {}", l.line, l.connection))
            .collect()
    }

    fn deadline(&self) -> Duration {
        Duration::from_secs(15)
    }

    fn admitted(&self, number: OperationNumber) -> Option<Admitted> {
        Some(Admitted {
            number,
            kind: akoe_model::operation::OperationKind::Send,
            payload: Payload::Send(SendPayload {
                to: vec!["bo@example.org".into()],
                cc: vec![],
                subject: Some(format!("Order {number}")),
                label: None,
                body: format!("Order {number} is ready."),
                reply_to: None,
            }),
            from: OWNER.parse().expect("a valid person id"),
            owner: vec![OWNER.parse().expect("a valid person id")],
            context: None,
        })
    }

    fn script_send(&mut self, play: SendPlay) -> bool {
        let refuse = |code: u16, why: &str| Reaction::Reply(code, why.to_owned());
        match play {
            SendPlay::Accept => {}
            SendPlay::Fail(SendFault::Unreachable) => self.fault(Step::Connect, Reaction::Drop),
            SendPlay::Fail(SendFault::Handshake) => {
                self.fault(Step::Auth, refuse(535, "5.7.8 authentication failed"));
            }
            SendPlay::Fail(SendFault::Destination) => {
                self.fault(Step::Rcpt, refuse(550, "5.1.1 no such user"));
            }
            SendPlay::Fail(SendFault::Content) => {
                self.fault(Step::Message, refuse(550, "5.6.0 content refused"));
            }
            // SMTP takes nothing before the final `.`: a break there is no transfer.
            SendPlay::Fail(SendFault::Transfer) => return false,
            SendPlay::Fail(SendFault::Reset) => self.fault(Step::Message, Reaction::Drop),
            SendPlay::Fail(SendFault::Silence) => self.fault(Step::Message, Reaction::Hang),
        }
        true
    }

    fn submissions(&self) -> usize {
        self.world.smtp.submissions().len()
    }

    fn follow_ups(&self) -> Vec<FollowUpKind> {
        vec![FollowUpKind::SentFiling {
            folder: "Sent".to_owned(),
        }]
    }

    fn scope(&self) -> Option<Scope> {
        Some(scope(Some("2026-11-01"), MailSelection::AllDelivered))
    }

    fn cache(&mut self) -> Option<Box<dyn ReadCache>> {
        Some(Box::new(MemoryCache::default()))
    }

    fn deliver(&mut self) -> Vec<NativeId> {
        vec![
            self.deliver_at("2026-11-10T09:00:00Z", &[]),
            self.deliver_at("2026-11-10T09:05:00Z", &[]),
        ]
    }

    fn owner(&self) -> Vec<PersonId> {
        vec![OWNER.parse().expect("a valid person id")]
    }

    fn deliver_precise(&mut self) -> Option<(NativeId, Timestamp)> {
        let at = "2026-11-10T09:30:15Z";
        Some((self.deliver_at(at, &[]), at.parse().expect("a valid time")))
    }

    fn place_rooms(&mut self) -> Vec<(NativeId, RoomFact)> {
        // A mail room is each account's own label room, never read from the server.
        vec![(
            self.deliver_at("2026-11-11T08:00:00Z", &[]),
            RoomFact::Direct,
        )]
    }

    fn place_thread(&mut self) -> Option<ThreadRef> {
        let root = self.deliver_at("2026-11-12T08:00:00Z", &[]);
        let reply = self.deliver_at("2026-11-12T09:00:00Z", std::slice::from_ref(&root));
        Some(ThreadRef {
            conversation: ConversationKey(12),
            message_ids: vec![root, reply],
            indexed: vec![],
            archive: Some("Archive".into()),
        })
    }

    fn reply_to(&mut self, thread: &ThreadRef) -> Option<NativeId> {
        Some(self.deliver_at("2026-11-13T08:00:00Z", &thread.message_ids))
    }

    fn adapter_without_archive(&mut self) -> Option<AdapterSet> {
        Some(self.adapter_with(false))
    }
}
