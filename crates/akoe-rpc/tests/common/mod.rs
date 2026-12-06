//! Values the round-trip tests share: a descriptor, a scope, a message, and
//! the round trip itself (§AR-rpc.1).

#![allow(dead_code)]

use akoe_model::Scope;
use akoe_model::scope::{LabelSelection, MailScope, MailSelection, NetworkScope, ScopeVersion};
use akoe_rpc::frame::{Answer, decode_answer, encode_answer};
use akoe_rpc::views::MessageView;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt::Debug;

pub fn p<T: std::str::FromStr>(s: &str) -> T
where
    T::Err: Debug,
{
    s.parse().unwrap()
}

pub fn descriptor() -> serde_json::Value {
    serde_json::json!({
        "akoe": 1, "account": "6f1c2a8e-0b3d-4c5e-9f7a-1b2c3d4e5f60",
        "conversation": 17, "generation": 3
    })
}

pub fn round<T: Serialize + DeserializeOwned + PartialEq + Debug>(answer: T) {
    let a = Answer::Ok(answer);
    let line = encode_answer(&a);
    assert!(line.starts_with("{\"ok\":"), "{line}");
    assert_eq!(decode_answer::<T>(&line).unwrap(), a, "{line}");
}

pub fn mail_scope() -> Scope {
    Scope {
        name: p("all"),
        version: ScopeVersion(1),
        start_date: Some(p("2026-11-05")),
        owner: vec![p("owner@example.org")],
        network: NetworkScope::Mail(MailScope {
            folders: vec!["INBOX".into()],
            sent: Some("Sent".into()),
            archive: Some("Archive".into()),
            selection: MailSelection::Filtered,
            excluded_senders: vec!["noreply@example.com".into()],
            labels: LabelSelection::Any,
        }),
    }
}

pub fn message() -> MessageView {
    MessageView {
        author: p("orders@supplier.example.org"),
        author_name: Some("Bo".into()),
        mine: false,
        when: p("2026-10-07T09:14:00Z"),
        text: "Can you deliver by Friday?".into(),
        attachments: Some(vec![]),
        reactions: None,
        task: None,
        revision: 1,
        edited: false,
        deleted: false,
        operation: None,
        as_project: None,
    }
}
