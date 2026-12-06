//! The `akoe:attention` envelope (§AR-forge.7).

use super::*;
use akoe_model::{GapId, Interval, OperationKind, OperationNumber};
use serde_json::json;

fn operation_10() -> AttentionItem {
    AttentionItem {
        account: "mail-me".parse().unwrap(),
        since: "2026-12-05T09:12:00Z".parse().unwrap(),
        resolve: "sudo -u akoe akoe resolve mail-me 10 sent|not-sent".into(),
        asks: true,
        what: AttentionWhat::Operation {
            operation: OperationNumber(10),
            kind: OperationKind::Reply,
            row: Some("mail-me:k1".into()),
        },
    }
}

fn receipt() -> AttentionItem {
    let interval = Interval {
        from: "2026-12-01T08:00:00Z".parse().unwrap(),
        to: "2026-12-01T11:00:00Z".parse().unwrap(),
    };
    AttentionItem {
        account: "wa-me".parse().unwrap(),
        since: "2026-12-02T10:00:00Z".parse().unwrap(),
        resolve: "nothing to do".into(),
        asks: false,
        what: AttentionWhat::Receipt {
            gap: GapId(3),
            interval,
            until: "2026-12-09T10:00:00Z".parse().unwrap(),
        },
    }
}

#[test]
fn the_unknown_operation_example_is_one_flagged_matter() {
    // §AR-forge.7's example: operation 10, and a merge that is not listed.
    let answer = AttentionAnswer {
        items: vec![operation_10()],
        changed_at: Some("2026-12-05T09:12:00Z".parse().unwrap()),
    };
    let printed = serde_json::to_value(envelope(answer)).unwrap();
    assert_eq!(
        printed,
        json!({"v": 1, "needs_response": true, "matters": [{"key": "akoe:attention",
            "kind": "status", "title": "Akoe: 1 needs you: mail-me operation 10 may have \
            reached the network", "state": "attention", "time": "2026-12-05T09:12:00Z",
            "data": {"items": [{"account": "mail-me", "item": "operation", "operation": 10,
            "kind": "reply", "row": "mail-me:k1", "since": "2026-12-05T09:12:00Z",
            "resolve": "sudo -u akoe akoe resolve mail-me 10 sent|not-sent", "asks": true}]}}]})
    );
}

#[test]
fn nothing_listed_ends_the_row() {
    let printed = serde_json::to_value(envelope(AttentionAnswer::default())).unwrap();
    assert_eq!(printed, json!({"v": 1, "matters": []}));
}

#[test]
fn a_receipt_alone_keeps_the_row_without_asking() {
    let answer = AttentionAnswer {
        items: vec![receipt()],
        changed_at: None,
    };
    let e = envelope(answer);
    assert_eq!(e.needs_response, Some(false));
    assert_eq!(
        e.matters[0].title,
        "Akoe: nothing needs you: wa-me messages between 2026-12-01T08:00Z and \
         2026-12-01T11:00Z acknowledged as lost"
    );
    assert_eq!(
        e.matters[0].time,
        Some("2026-12-02T10:00:00Z".parse().unwrap())
    );
}

#[test]
fn the_title_counts_only_what_asks() {
    let mut second = operation_10();
    second.account = "wa-me".parse().unwrap();
    let items = [receipt(), operation_10(), second];
    assert_eq!(
        title(&items),
        "Akoe: 2 need you: mail-me operation 10 may have reached the network"
    );
}

#[test]
fn an_account_whose_store_did_not_open_asks_for_a_reload() {
    // §AR-rpc.2.4: an account whose store did not open again, resolved by `reload`.
    let item = AttentionItem {
        account: "mail-shop".parse().unwrap(),
        since: "2026-12-06T09:00:00Z".parse().unwrap(),
        resolve: "sudo -u akoe akoe reload".into(),
        asks: true,
        what: AttentionWhat::Unopened,
    };
    let printed = serde_json::to_value(&item).unwrap();
    assert_eq!(
        printed,
        json!({"account": "mail-shop", "item": "unopened", "since": "2026-12-06T09:00:00Z",
            "resolve": "sudo -u akoe akoe reload", "asks": true})
    );
    assert_eq!(
        serde_json::from_value::<AttentionItem>(printed).unwrap(),
        item
    );
    let e = envelope(AttentionAnswer {
        items: vec![item],
        changed_at: None,
    });
    assert_eq!(e.needs_response, Some(true));
    assert_eq!(
        e.matters[0].title,
        "Akoe: 1 needs you: mail-shop store did not open"
    );
}
