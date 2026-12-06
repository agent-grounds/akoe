//! The adapter traits and the set of capabilities the actor holds per account
//! (§AR-networks.2).
//!
//! `Reader` vouches by a read that completes during the request; `Keeper` by a
//! lease from its live session (§AR-networks.1). `Sender::attempt` makes one
//! submission and never retries: library retries, reconnect-and-resend and
//! pools that replay a request are turned off, and the conformance kit asserts
//! it (§AR-testing.3).

use async_trait::async_trait;

use crate::cache::ReadCache;
use crate::facts::NetworkFacts;
use crate::observation::{Observation, ReadFailure};
use crate::send::{Admitted, Attempt, FollowUp, Frozen, Transient};
use crate::settle::{Settle, ThreadRef};
use crate::sink::{EventSink, SessionEnd};
use akoe_model::diagnosis::Refusal;
use akoe_model::mail::MailHeaders;
use akoe_model::{NativeId, Scope};

/// Every adapter states its network's facts (§AR-networks.2).
pub trait Adapter: Send {
    /// What the network can and cannot do.
    fn facts(&self) -> NetworkFacts;
}

/// A network whose history Akoe reads at refresh: mail, Slack, Discord and
/// Matrix (§AR-networks.1).
#[async_trait]
pub trait Reader: Adapter {
    /// Reads the scope now. The observation is complete for the scope, or the
    /// read fails naming what did not finish; a partial read is never an
    /// observation (§FS-record.1.2). Mail reads with `EXAMINE` and
    /// `BODY.PEEK` and changes nothing on the server (§AR-networks.4).
    async fn observe(
        &mut self,
        scope: &Scope,
        cache: &mut dyn ReadCache,
    ) -> Result<Observation, ReadFailure>;
}

/// A network whose session Akoe keeps: WhatsApp and Signal (§AR-networks.1).
#[async_trait]
pub trait Keeper: Adapter {
    /// Runs the receiving session until its connection ends. Each event goes
    /// through `sink.commit`, and a message is acknowledged to the network only
    /// after `commit` returns (§FS-record.3.5); nothing a contact could see is
    /// sent on reception (§FS-record.5).
    async fn run(&mut self, sink: EventSink) -> SessionEnd;
}

/// A network Akoe can send on (§AR-networks.2).
#[async_trait]
pub trait Sender: Adapter {
    /// Renders an admitted operation into the exact bytes to submit, and the
    /// native id assigned before submission where the network lets it (a mail
    /// `Message-ID`). Synchronous: it runs inside the admission transaction
    /// (§AR-ledger.2 step 8). It refuses only what it cannot render.
    fn render(&self, op: &Admitted) -> Result<Frozen, Refusal>;

    /// Makes the one submission of the frozen bytes, with no retry of its own.
    /// A failure before any byte could reach the network is `Rejected`; after
    /// that point and without an acknowledgement, `Unknown` (§AR-networks.2).
    async fn attempt(&mut self, frozen: &Frozen) -> Attempt;

    /// Does work owed by an accepted operation, such as a label or the Sent
    /// filing, on a connection of its own; never submits the message again
    /// (§AR-ledger.3).
    async fn follow_up(&mut self, follow_up: &FollowUp) -> Result<(), Transient>;

    /// A second handle on this sender, for an attempt, a follow-up or a read
    /// the actor runs off its task while `render` stays reachable for the
    /// next admission (§AR-ledger.3.1). None where it cannot be shared: the
    /// actor then lends the sender out and waits for it to come back.
    fn share(&self) -> Option<Box<dyn Sender>> {
        None
    }

    /// Reads the headers of message `id` from the server on a connection of
    /// its own, as a read's header fetch does, for a mail reply whose newest
    /// message the mail index lacks (§AR-networks.4); none where every
    /// declared folder was searched and none holds it, which means the
    /// message is gone, not an unfinished read. A network with no mail
    /// headers has none to read.
    async fn headers_of(&mut self, id: &NativeId) -> Result<Option<MailHeaders>, ReadFailure> {
        let _ = id;
        Err(ReadFailure::incomplete("a read of mail headers"))
    }

    /// Reads the words of message `id` on a connection of its own, without
    /// marking it read, to finish a stale refusal's diagnosis where the store
    /// keeps no words; none where the read did not finish (§AR-ledger.2,
    /// §AR-store.4).
    async fn words_of(&mut self, id: &NativeId) -> Option<String> {
        let _ = id;
        None
    }
}

/// A network with an archive of the owner's own: mail only (§AR-networks.4).
#[async_trait]
pub trait Settler: Adapter {
    /// Moves the thread into the account's archive folder on a connection of
    /// its own, between observations; a thread already there is `Settled`
    /// (§AR-overview.4.3). It writes nothing to Akoe's record.
    async fn settle(&mut self, thread: &ThreadRef) -> Settle;
}

/// The capabilities one account's adapter offers, each a separate object the
/// actor can hold, lend or move (§AR-overview.3).
#[derive(Default)]
pub struct AdapterSet {
    /// The history reader, for a reader network.
    pub reader: Option<Box<dyn Reader>>,
    /// The session keeper, for a keeper network.
    pub keeper: Option<Box<dyn Keeper>>,
    /// The sender, where the account can send.
    pub sender: Option<Box<dyn Sender>>,
    /// The settler, mail only.
    pub settler: Option<Box<dyn Settler>>,
}

impl AdapterSet {
    /// The facts, from whichever capability is present.
    pub fn facts(&self) -> Option<NetworkFacts> {
        if let Some(r) = &self.reader {
            return Some(r.facts());
        }
        if let Some(k) = &self.keeper {
            return Some(k.facts());
        }
        if let Some(s) = &self.sender {
            return Some(s.facts());
        }
        self.settler.as_ref().map(|s| s.facts())
    }
}

impl std::fmt::Debug for AdapterSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdapterSet")
            .field("reader", &self.reader.is_some())
            .field("keeper", &self.keeper.is_some())
            .field("sender", &self.sender.is_some())
            .field("settler", &self.settler.is_some())
            .finish()
    }
}
