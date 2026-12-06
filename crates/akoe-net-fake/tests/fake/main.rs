//! The scripted network does what it was told and counts what it was asked,
//! steered from outside through its directory, and the conformance kit holds
//! it to §AR-testing.3 (§AR-testing.2, §AR-testing.4).

mod conformance;
mod control;
mod keeper;
mod reader;
mod sender;

use akoe_model::payload::{Payload, SendPayload};
use akoe_model::scope::{LabelSelection, MailScope, MailSelection, NetworkScope, ScopeVersion};
use akoe_model::{OperationKind, OperationNumber, Scope, ScopeName, Timestamp};
use akoe_net::send::Admitted;

/// The fake network's clock at the start of every test.
pub fn now() -> Timestamp {
    "2026-12-05T09:00:00Z".parse().unwrap()
}

/// A mail scope reading all delivered mail plus Sent.
pub fn scope() -> Scope {
    Scope {
        name: ScopeName::all(),
        version: ScopeVersion(1),
        start_date: None,
        owner: vec!["owner@example.org".parse().unwrap()],
        network: NetworkScope::Mail(MailScope {
            folders: vec!["INBOX".into()],
            sent: Some("Sent".into()),
            archive: Some("Archive".into()),
            selection: MailSelection::AllDelivered,
            excluded_senders: vec![],
            labels: LabelSelection::Any,
        }),
    }
}

/// Operation `n`, a reply saying "Thanks, confirmed.".
pub fn reply(n: u64) -> Admitted {
    Admitted {
        number: OperationNumber(n),
        kind: OperationKind::Reply,
        payload: Payload::Reply {
            text: "Thanks, confirmed.".into(),
        },
        from: "owner@example.org".parse().unwrap(),
        owner: vec![],
        context: None,
    }
}

/// Operation `n`, a new mail to Ana.
pub fn send(n: u64) -> Admitted {
    Admitted {
        payload: Payload::Send(SendPayload {
            to: vec!["ana@example.org".into()],
            cc: vec![],
            subject: Some("Order".into()),
            label: None,
            body: format!("Order {n} is confirmed."),
            reply_to: None,
        }),
        kind: OperationKind::Send,
        ..reply(n)
    }
}
