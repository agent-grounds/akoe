//! The accounts, requests and harness the ledger's tests share: a store in
//! memory and the scripted network of `akoe-net-fake` (§AR-testing.2).
//!
//! Nothing here is real: addresses are under example.org, numbers are
//! 1555-style, and people are Ana, Bo and Cy (§FS-privacy.3).

use std::sync::Mutex;
use std::time::Duration;

use akoe_ledger::{
    Account, Admission, Answer, Asked, Clock, Filing, KillSwitch, LedgerError, NoKill, Request,
    admit, admit_and_attempt,
};
use akoe_model::network::Shape;
use akoe_model::payload::SendPayload;
use akoe_model::{
    AccountUuid, ConversationKey, Generation, Network, OperationNumber, Outcome, ReplyDescriptor,
    TimePrecision, Timestamp,
};
use akoe_net::AdapterSet;
use akoe_net::facts::{EditReporting, NetworkFacts, WordsKept};
use akoe_net::send::Attempt;
use akoe_net_fake::FakeNetwork;

use crate::memory::MemoryStore;
use crate::world::t;

/// The account's UUID, which every descriptor here names.
pub fn uuid() -> AccountUuid {
    "0b6e5c1a-7d2f-4e8b-9c3d-2a1f0e9d8c7b".parse().unwrap()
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
pub fn mail_me() -> Account {
    Account {
        name: "mail-me".parse().unwrap(),
        uuid: uuid(),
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

/// `wa-me`, a keeper whose words the record keeps.
pub fn wa_me(lease_held: bool) -> Account {
    Account {
        name: "wa-me".parse().unwrap(),
        facts: NetworkFacts {
            network: Network::WhatsApp,
            shape: Shape::Keeper,
            can_send: true,
            can_settle: false,
            has_tasks: false,
            edits: EditReporting::Live,
            deletions: EditReporting::Live,
            reports_reactions: true,
            observes_attachments: true,
            issues_links: false,
            words: WordsKept::Record,
            precision: TimePrecision::Seconds,
        },
        lease_held,
        from: "15550100@s.whatsapp.net".parse().unwrap(),
        owner: vec!["15550100@s.whatsapp.net".parse().unwrap()],
        filing: Filing::default(),
        ..mail_me()
    }
}

/// ephor's reply on `conversation` at `generation`.
pub fn reply(conversation: ConversationKey, generation: u64, text: &str) -> Request {
    Request {
        uid: 1000,
        asked: Asked::Reply {
            target: descriptor(conversation, generation),
            text: text.into(),
        },
        headers: None,
    }
}

/// A descriptor of this account.
pub fn descriptor(conversation: ConversationKey, generation: u64) -> ReplyDescriptor {
    ReplyDescriptor::new(uuid(), conversation, Generation(generation))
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

/// A chat send under `key` to the stream `to`, as `akoe send --to` asks on a
/// keeper: no subject, no label.
pub fn chat_send(key: &str, to: &str, body: &str) -> Request {
    let mut request = send(key, body);
    if let Asked::Send {
        payload, stream, ..
    } = &mut request.asked
    {
        payload.to = vec![to.into()];
        payload.subject = None;
        payload.label = None;
        *stream = Some(to.parse().unwrap());
    }
    request
}

/// One account's store and scripted network.
pub struct Harness {
    pub store: MemoryStore,
    pub net: FakeNetwork,
    pub set: AdapterSet,
    pub account: Account,
    pub clock: Ticking,
}

impl Harness {
    /// A harness for `account`, its network scripted from its facts.
    pub fn new(account: Account) -> Self {
        let now = t("2026-10-13T14:00:00Z");
        let net = FakeNetwork::new(account.facts.clone(), now);
        let set = net.adapter_set();
        Self {
            store: MemoryStore::default(),
            net,
            set,
            account,
            clock: Ticking(Mutex::new(now)),
        }
    }

    /// `mail-me`, numbering operations from `first`.
    pub fn mail(first: u64) -> Self {
        let mut h = Self::new(mail_me());
        h.store.state.first_number = first;
        h
    }

    /// The network's next attempt answers `attempt`.
    pub fn next_attempt(&self, attempt: Attempt) {
        self.net.script().attempts.push_back(attempt);
    }

    /// The network's next attempt times out after the final `.`.
    pub fn next_unknown(&self) {
        self.next_attempt(Attempt::Unknown {
            why: "timeout after the final .".into(),
        });
    }

    /// Admits only.
    pub fn admit(&mut self, request: &Request) -> Admission {
        let sender = self.set.sender.as_deref();
        admit(
            &mut self.store,
            &self.account,
            sender,
            request,
            self.clock.now(),
        )
        .unwrap()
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
        let sender = self.set.sender.as_deref_mut();
        admit_and_attempt(
            &mut self.store,
            &self.account,
            sender,
            request,
            &self.clock,
            kill,
        )
        .await
    }

    /// How many submissions the network saw.
    pub fn attempts(&self) -> usize {
        self.net.submissions().len()
    }
}

/// The answer an admission gave, or a panic naming what it was.
pub fn answered(admission: Admission) -> Answer {
    match admission {
        Admission::Answered(answer) => answer,
        other => panic!("not answered: {other:?}"),
    }
}

/// Asserts an answer is an acceptance of `number`.
pub fn assert_accepted(admission: Admission, number: u64, attempted_now: bool) {
    let answer = answered(admission);
    assert_eq!(answer.outcome, Outcome::Accepted, "{answer:?}");
    assert_eq!(answer.operation, Some(OperationNumber(number)));
    assert_eq!(answer.attempted_now, attempted_now);
}

/// The refusal's diagnosis, as a client prints it, or a panic.
pub fn refused(admission: Admission) -> String {
    match admission {
        Admission::Refused(r) => r.refusal.to_string(),
        other => panic!("not refused: {other:?}"),
    }
}
