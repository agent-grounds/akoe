//! What an account's actor owns, and what a method sees of it while it runs
//! on the actor (§AR-overview.3).
//!
//! [`AccountCtx`] is the account's whole state: its configuration, its one
//! store connection, its adapter's capabilities, a keeper's lease, the clocks
//! and the kill switch. Only the actor holds it, so the store has exactly one
//! writer and admission needs no lock beyond the actor itself (§AR-ledger.2).
//! A method reaches it through [`super::AccountHandle::run`]; the ledger
//! reaches the store through [`AccountCtx::ledger`].

use std::sync::Arc;

use akoe_config::QuotaLevel;
use akoe_ledger::{Account as LedgerAccount, Filing};
use akoe_model::{AccountName, Network, PersonId, Timestamp};
use akoe_net::lease::{Lease, LeaseStatus, MonoTime};
use akoe_net::{AdapterSet, NetworkFacts};
use akoe_net_mail::MailFolders;
use akoe_rpc::RpcError;
use akoe_store::{Store, TroubleKind};

use crate::clock::DaemonClock;
use crate::kill::Kill;
use crate::ledger_store::{AccountSide, Copies, Cutting, LedgerDb};
use crate::log::Line;
use crate::send::follow_up::Following;

use super::{AccountHandle, WeakHandle};

/// One account's state, owned by its actor.
pub struct AccountCtx {
    /// The account's file, as loaded (§FS-privacy.2.1.1).
    pub config: akoe_config::Account,
    /// The owner's identities on its network, across every account
    /// (§FS-names.4.2).
    pub owner: Vec<PersonId>,
    /// The account's one store connection (§AR-store.1).
    pub store: Store,
    /// Its adapter's capabilities; a method may take the sender out for an
    /// attempt and put it back (§AR-ledger.3).
    pub adapters: AdapterSet,
    /// Its network's facts, where an adapter states them.
    pub facts: Option<NetworkFacts>,
    /// Why it has no adapter, where it has none.
    pub missing: Option<String>,
    /// A keeper's lease, which every keeper starts without (§AR-networks.3,
    /// §AR-overview.5); none on a reader.
    pub lease: Option<Lease>,
    /// The wall and monotonic clocks.
    pub clock: Arc<dyn DaemonClock>,
    /// The kill switch (§AR-testing.5).
    pub kill: Kill,
    /// The fake network the account runs on, where it runs on one
    /// (§AR-testing.4.1).
    #[cfg(feature = "fake-network")]
    pub fake: Option<akoe_net_fake::FakeNetwork>,
    /// The send path's state between visits: requests joined to an attempt
    /// in flight, a lent sender (§AR-ledger.3).
    pub send: crate::send::SendState,
    /// Whether a follow-up pass runs on the account, shared with every actor
    /// the account has had, so two never try one follow-up at once
    /// (§AR-ledger.3.1).
    pub following: Following,
    /// Where the record stood against its quota when the quota troubles were
    /// last written; none until the actor first writes them.
    pub(crate) quota_noted: Option<QuotaLevel>,
    pub(crate) inbox: Option<WeakHandle>,
}

impl AccountCtx {
    /// The account's name.
    pub fn name(&self) -> &AccountName {
        &self.config.name
    }

    /// Its network.
    pub fn network(&self) -> Network {
        self.config.network
    }

    /// The wall clock.
    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// The monotonic clock.
    pub fn mono(&self) -> MonoTime {
        self.clock.mono()
    }

    /// Raises the quota trouble where the record now stands and clears the
    /// other: `quota-full` once it reaches the quota, `quota-warning` once it
    /// passes the warning level, neither below it or with no quota declared.
    /// The actor runs it on start and after every job, such as a visit or a
    /// purge, and writes only when the level moved, in a commit the quota does
    /// not check (§AR-store.5.1, §FS-record.4.3).
    pub(crate) fn note_quota(&mut self) {
        let level = match self.config.quota {
            None => QuotaLevel::Under,
            Some(q) => match self.store.record_bytes() {
                Ok(bytes) => q.level(bytes),
                Err(_) => return,
            },
        };
        if self.quota_noted == Some(level) {
            return;
        }
        let now = self.now();
        let written = (|| {
            let tx = self.store.begin()?;
            for (kind, at) in [
                (TroubleKind::QuotaWarning, QuotaLevel::Warning),
                (TroubleKind::QuotaFull, QuotaLevel::Full),
            ] {
                if level == at {
                    tx.raise_trouble(kind, now)?;
                } else {
                    tx.clear_trouble(kind, now)?;
                }
            }
            tx.commit()
        })();
        let line = Line::new("record quota").account(&self.config.name);
        match (written, level) {
            (Err(_), _) => line.outcome("not-written").warn(),
            (Ok(()), QuotaLevel::Under) => {
                if self.quota_noted.is_some() {
                    line.outcome("under").info();
                }
                self.quota_noted = Some(level);
            }
            (Ok(()), QuotaLevel::Warning) => {
                line.outcome("warning").warn();
                self.quota_noted = Some(level);
            }
            (Ok(()), QuotaLevel::Full) => {
                line.outcome("full").warn();
                self.quota_noted = Some(level);
            }
        }
    }

    /// A handle on this actor, for work a method finishes off the actor and
    /// brings back to it, such as an attempt (§AR-ledger.3); none once the
    /// daemon has let the account go.
    pub fn handle(&self) -> Option<AccountHandle> {
        self.inbox.as_ref()?.upgrade()
    }

    /// The keeper's lease now; none on a reader (§AR-networks.3).
    pub fn lease_status(&self) -> Option<LeaseStatus> {
        self.lease.as_ref().map(|l| l.status(self.mono()))
    }

    /// What the store side of the ledger needs: the mail address a label room
    /// is spelled with, how Akoe's own chat message is cut, and which copy of
    /// a mail speaks for it.
    pub fn side(&self, cutting: Option<Cutting>) -> AccountSide {
        AccountSide {
            mail_address: self.config.mail.as_ref().map(|m| m.address.clone()),
            cutting,
            copies: self.copies(),
        }
    }

    /// Which copy of a mail speaks for it, as a read picks it: by the folders
    /// the account's mail scopes read and the owner's identities, as each
    /// scope carries them (§AR-networks.4.1).
    pub fn copies(&self) -> Copies {
        Copies {
            folders: MailFolders::from_scopes(&self.config.scopes()),
            owner: self.owner.clone(),
        }
    }

    /// The ledger's view of the store, for admission, the attempt, recovery
    /// and resolving (§AR-ledger); `cutting` places Akoe's own chat message.
    pub fn ledger(&mut self, cutting: Option<Cutting>) -> LedgerDb<'_> {
        let side = self.side(cutting);
        LedgerDb::new(&mut self.store, &*self.clock, side)
    }

    /// Its network's facts: its adapter's, or with no adapter what the
    /// network is known to be without one (§AR-overview.5.1).
    pub fn network_facts(&self) -> Option<NetworkFacts> {
        self.facts
            .clone()
            .or_else(|| crate::adapters::facts_without_adapter(self.network()))
    }

    /// The account as admission reads it (§AR-ledger.2). An account with no
    /// adapter is read as one that cannot send, so its lookup and a restore's
    /// hold answer as on any account, and anything new is refused at the
    /// Allowed step (§AR-ledger.2 step 7, §AR-rpc.3.1). One with no identity
    /// of its own yet, or of a network this build knows nothing of, cannot be
    /// admitted to.
    pub fn ledger_account(&mut self) -> Result<LedgerAccount, RpcError> {
        let why = || {
            self.missing
                .clone()
                .unwrap_or_else(|| "no adapter".to_owned())
        };
        let facts = self
            .network_facts()
            .ok_or_else(|| RpcError::internal(why()))?;
        let record = self
            .store
            .read()
            .and_then(|tx| tx.account())
            .map_err(|e| RpcError::internal(format!("the store cannot be read: {e}")))?;
        let from = self
            .config
            .identity
            .clone()
            .or_else(|| record.identity.clone())
            .or_else(|| {
                let address = &self.config.mail.as_ref()?.address;
                address.parse().ok()
            })
            .ok_or_else(|| RpcError::internal("the account has no identity: pair it first"))?;
        let lease_held = matches!(self.lease_status(), Some(LeaseStatus::Held(_)));
        let mail = self.config.mail.as_ref();
        let sent_folder = mail.filter(|m| !m.gmail).and_then(|_| {
            self.config
                .sources
                .iter()
                .find_map(|s| match &s.scope.network {
                    akoe_model::scope::NetworkScope::Mail(m) => m.sent.clone(),
                    _ => None,
                })
        });
        Ok(LedgerAccount {
            name: self.config.name.clone(),
            uuid: record.uuid,
            facts,
            lease_held,
            senders: self.config.senders.clone(),
            replies: self.config.replies,
            quota: self.config.quota.as_ref().map(|q| q.bytes),
            from,
            owner: self.owner.clone(),
            filing: Filing {
                sent_folder,
                server_labels: mail.is_some_and(|m| m.gmail),
            },
        })
    }
}
