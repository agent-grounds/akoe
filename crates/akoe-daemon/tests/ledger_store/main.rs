//! The ledger over the account's SQLite file: `akoe-ledger`'s rules run on
//! `akoe-store` through the daemon's store adapter, with `akoe-net-fake` as the
//! network (§AR-ledger, §AR-store.3).
//!
//! Nothing here is real: addresses are under example.org, numbers are
//! 1555-style, and people are Ana and Bo (§FS-privacy.3).

mod admin;
mod chat;
mod mail;
mod merges;
mod recovery;
mod tasks;

use std::sync::Mutex;
use std::time::Duration;

use akoe_daemon::ledger_store::{AccountSide, Copies, LedgerDb, observe};
use akoe_ledger::{
    Account, Admission, Answer, Asked, Clock, Filing, KillSwitch, LedgerError, LedgerStore,
    LedgerTx, NoKill, Request, admit_and_attempt,
};
use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};
use akoe_model::message::{Addressing, Attachments, ObservedMessage};
use akoe_model::payload::SendPayload;
use akoe_model::{AccountUuid, ConversationKey, Generation, NativeId, ReplyDescriptor, Timestamp};
use akoe_net::AdapterSet;
use akoe_net::facts::NetworkFacts;
use akoe_net_fake::FakeNetwork;
use akoe_net_mail::MailFolders;
use akoe_store::{ConversationVenue, NewConversation, NewMessage, Recorded, Store};

/// The supplier every fixture thread hears from.
pub const SUPPLIER: &str = "orders@supplier.example.org";

/// A timestamp from RFC 3339.
pub fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

/// A native id.
pub fn id(s: &str) -> NativeId {
    s.parse().unwrap()
}

/// A clock that moves one second per reading.
#[derive(Debug)]
pub struct Ticking(pub Mutex<Timestamp>);

impl Clock for Ticking {
    fn now(&self) -> Timestamp {
        let mut now = self.0.lock().unwrap();
        *now = now.plus(Duration::from_secs(1));
        *now
    }
}

/// `mail-me` on an ordinary IMAP server: files a Sent copy, no server labels.
pub fn mail_me(uuid: AccountUuid) -> Account {
    Account {
        name: "mail-me".parse().unwrap(),
        uuid,
        facts: NetworkFacts::mail(true),
        lease_held: false,
        senders: vec!["crop-warden".parse().unwrap()],
        replies: true,
        quota: None,
        from: "owner@example.org".parse().unwrap(),
        owner: vec!["owner@example.org".parse().unwrap()],
        filing: Filing {
            sent_folder: Some("Sent".into()),
            server_labels: false,
        },
    }
}

/// One account's store on disk and its scripted network.
pub struct Harness {
    /// The account's store, in a temporary directory.
    pub store: Store,
    /// The scripted network.
    pub net: FakeNetwork,
    /// The network's capabilities, as the actor holds them.
    pub set: AdapterSet,
    /// The account as the ledger reads it.
    pub account: Account,
    /// The time.
    pub clock: Ticking,
    /// What the store side needs of the account.
    pub side: AccountSide,
    _dir: tempfile::TempDir,
}

impl Harness {
    /// A store for `account`, whose network is scripted from its facts.
    pub fn new(account: impl FnOnce(AccountUuid) -> Account, side: AccountSide) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("acct").join("store.sqlite")).unwrap();
        let uuid = store.read().unwrap().account().unwrap().uuid;
        let account = account(uuid);
        let now = t("2026-10-13T14:00:00Z");
        let net = FakeNetwork::new(account.facts.clone(), now);
        let set = net.adapter_set();
        Self {
            store,
            net,
            set,
            account,
            clock: Ticking(Mutex::new(now)),
            side,
            _dir: dir,
        }
    }

    /// `mail-me`, with label rooms spelled under its address, reading INBOX,
    /// Archive and Sent.
    pub fn mail() -> Self {
        let side = AccountSide {
            mail_address: Some("owner@example.org".into()),
            cutting: None,
            copies: Copies {
                folders: MailFolders {
                    incoming: vec!["INBOX".into()],
                    sent: Some("Sent".into()),
                    other_sent: vec![],
                    archives: vec!["Archive".into()],
                },
                owner: vec!["owner@example.org".parse().unwrap()],
            },
        };
        Self::new(mail_me, side)
    }

    /// The ledger's view of the store.
    pub fn db(&mut self) -> LedgerDb<'_> {
        LedgerDb::new(&mut self.store, &self.clock, self.side.clone())
    }

    /// Admits and attempts, as the actor does for one request.
    pub async fn press(&mut self, request: &Request) -> Admission {
        self.press_with(request, &mut NoKill).await.unwrap()
    }

    /// Admits and attempts, with a kill switch.
    pub async fn press_with(
        &mut self,
        request: &Request,
        kill: &mut dyn KillSwitch,
    ) -> Result<Admission, LedgerError> {
        let mut db = LedgerDb::new(&mut self.store, &self.clock, self.side.clone());
        let sender = self.set.sender.as_deref_mut();
        admit_and_attempt(&mut db, &self.account, sender, request, &self.clock, kill).await
    }

    /// A mail thread the reader saw: each message observed in one
    /// transaction, with its row in the mail index unless `indexed` is false.
    pub fn thread(&mut self, ids: &[&str], indexed: bool) -> ConversationKey {
        let tx = self.store.begin().unwrap();
        let created = tx
            .create_conversation(&NewConversation {
                venue: ConversationVenue::MailThread,
                room: None,
                parent_unknown: false,
                first_seen: t("2026-10-13T09:00:00Z"),
            })
            .unwrap();
        tx.commit().unwrap();
        for (n, m) in ids.iter().enumerate() {
            self.observe(created.key, m, n as u64, indexed);
        }
        created.key
    }

    /// The supplier's message `native`, `minute` minutes after nine.
    pub fn observe(&mut self, key: ConversationKey, native: &str, minute: u64, indexed: bool) {
        let recorded = self.observe_from(key, native, SUPPLIER, minute, indexed);
        assert!(recorded.new);
    }

    /// `author`'s message `native`, `minute` minutes after nine, recorded as
    /// the actor records a read: its generation from the ledger's rule, in one
    /// transaction (§AR-ledger.5, §AR-overview.4.1).
    pub fn observe_from(
        &mut self,
        key: ConversationKey,
        native: &str,
        author: &str,
        minute: u64,
        indexed: bool,
    ) -> Recorded {
        let at = t("2026-10-13T09:00:00Z").plus(Duration::from_secs(60 * minute));
        let message = ObservedMessage {
            native_id: id(native),
            author: author.parse().unwrap(),
            author_name: None,
            sent_at: at,
            received_at: Some(at),
            words: None,
            attachments: Attachments::Unknown,
            addressing: Addressing::default(),
            task: None,
            thread_mark: None,
            recipients: None,
        };
        let mut db = LedgerDb::new(&mut self.store, &self.clock, self.side.clone());
        let mut tx = db.begin().unwrap();
        let unit = tx.store().newest_unit(key).unwrap();
        let new = NewMessage {
            message: &message,
            mine: author == "owner@example.org",
            addresses_owner: false,
            keep_words: false,
        };
        let recorded = observe::message(&mut tx, key, unit, &new).unwrap();
        if indexed {
            tx.store()
                .put_mail_row(&index_row(native, minute as u32 + 1, at))
                .unwrap();
        }
        tx.commit().unwrap();
        recorded
    }

    /// The generation of `key`'s merge set.
    pub fn generation(&mut self, key: ConversationKey) -> Generation {
        self.store.read().unwrap().generation(key).unwrap()
    }

    /// The account's observation sequence, which every write moves.
    pub fn sequence(&mut self) -> u64 {
        self.store.read().unwrap().sequence().unwrap()
    }
}

fn index_row(native: &str, uid: u32, at: Timestamp) -> MailIndexRow {
    MailIndexRow {
        location: MailLocation {
            folder: "INBOX".into(),
            uidvalidity: 7,
            uid,
        },
        headers: MailHeaders {
            message_id: Some(id(native)),
            subject: Some("Order 12".into()),
            from: vec!["orders@supplier.example.org".into()],
            to: vec!["owner@example.org".into()],
            ..MailHeaders::default()
        },
        bcc: vec![],
        date: Some(at),
        internal_date: at,
        size: 1200,
        flags: vec![],
        bulk: false,
        list_post: None,
    }
}

/// ephor's reply on `conversation` at `generation`.
pub fn reply(h: &Harness, conversation: ConversationKey, generation: u64, text: &str) -> Request {
    Request {
        uid: 1000,
        asked: Asked::Reply {
            target: ReplyDescriptor::new(h.account.uuid, conversation, Generation(generation)),
            text: text.into(),
        },
        headers: None,
    }
}

/// crop-warden's new mail under `key`.
pub fn send(key: &str, body: &str) -> Request {
    Request {
        uid: 1001,
        asked: Asked::Send {
            as_project: "crop-warden".parse().unwrap(),
            key: key.parse().unwrap(),
            payload: SendPayload {
                to: vec!["orders@supplier.example.org".into()],
                cc: vec![],
                subject: Some("Seed potatoes".into()),
                label: Some("suppliers".into()),
                body: body.into(),
                reply_to: None,
            },
            stream: None,
        },
        headers: None,
    }
}

/// The answer an admission gave, or a panic naming what it was.
pub fn answered(admission: Admission) -> Answer {
    match admission {
        Admission::Answered(answer) => answer,
        other => panic!("not answered: {other:?}"),
    }
}

/// The refusal's diagnosis, as a client prints it, or a panic.
pub fn refused(admission: Admission) -> String {
    match admission {
        Admission::Refused(r) => r.refusal.to_string(),
        other => panic!("not refused: {other:?}"),
    }
}
