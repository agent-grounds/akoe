//! Every answer survives the wire unchanged, and the exits follow the answer
//! (§AR-rpc.1, §AR-rpc.2, §AR-rpc.3).

mod common;

use akoe_model::scope::{MailSelection, RoomMode};
use akoe_model::{AttentionMode, OperationKind, OperationNumber, OperationState, Outcome, Room};
use akoe_rpc::answer_admin::*;
use akoe_rpc::answer_read::*;
use akoe_rpc::answer_send::*;
use akoe_rpc::views::*;
use common::*;

#[test]
fn every_read_answer_round_trips() {
    let ts = || p("2026-12-05T09:12:00Z");
    let gap = || akoe_model::Interval {
        from: p("2026-12-01T08:00:00Z"),
        to: p("2026-12-01T11:00:00Z"),
    };
    round(MessagesAnswer {
        precision: akoe_model::TimePrecision::Seconds,
        units: vec![UnitView {
            id: p("k1"),
            kind: akoe_model::UnitKind::Thread,
            title: "Order 12".into(),
            url: None,
            updated_at: ts(),
            room: None,
            reasons: vec![akoe_model::Reason::InThread],
            messages: vec![message()],
            reply: Some(serde_json::from_value(descriptor()).unwrap()),
        }],
    });
    round(ThreadAnswer {
        conversation: p("15550142@s.whatsapp.net~4"),
        units: vec![ThreadUnit {
            id: p("15550142@s.whatsapp.net~3"),
            kind: akoe_model::UnitKind::Episode,
            title: "Ana: See you Friday".into(),
            room: None,
            seal: Some(akoe_model::Seal {
                at: ts(),
                reason: akoe_model::SealReason::Closed,
            }),
            retired: false,
            messages: vec![MessageView {
                mine: true,
                operation: Some(OperationNumber(9)),
                as_project: Some(p("rhei")),
                ..message()
            }],
            reply: None,
        }],
        merged: vec![MergeView {
            id: p("k4"),
            found_at: ts(),
        }],
    });
    round(OperationAnswer::Recorded(Box::new(OperationView {
        number: OperationNumber(41),
        kind: OperationKind::Send,
        state: OperationState::Accepted,
        outcome: Some(Outcome::Accepted),
        key: Some(p("lead-12-outreach-1")),
        as_project: Some(p("crop-warden")),
        conversation: p("k9"),
        finding: None,
        evidence: vec![],
        admitted_at: ts(),
        attempted_at: Some(ts()),
        outcome_at: Some(ts()),
        native_id: Some(p("<akoe.41.3f9c@example.org>")),
        network_id: None,
        note: None,
    })));
    round(OperationAnswer::Held(RestoreHold {
        operation: None,
        outcome: Outcome::Unknown,
        note: "restored from a copy of 2026-10-12".into(),
        copy: p("2026-10-12"),
    }));
    round(WaitAnswer {
        cursor: Cursor("c:1847".into()),
        conversations: vec![p("k9")],
        inbound: true,
        incomparable: false,
    });
    round(StatusAnswer {
        accounts: vec![AccountStatus {
            account: p("wa-me"),
            network: akoe_model::Network::WhatsApp,
            vouches: false,
            why_not: Some("cannot vouch: no network evidence for 121s".into()),
            gaps: vec![GapView {
                id: p("2"),
                interval: gap(),
                acknowledged: false,
                receipt_until: None,
            }],
            record_bytes: 1024,
            quota_bytes: 2_147_483_648,
            unknown_operations: vec![OperationNumber(10)],
            restored_from: None,
        }],
    });
    round(AttentionAnswer {
        items: vec![
            AttentionItem {
                account: p("mail-me"),
                since: ts(),
                resolve: "sudo -u akoe akoe resolve mail-me 10 sent|not-sent".into(),
                asks: true,
                what: AttentionWhat::Operation {
                    operation: OperationNumber(10),
                    kind: OperationKind::Reply,
                    row: Some("mail-me:k1".into()),
                },
            },
            AttentionItem {
                account: p("wa-me"),
                since: ts(),
                resolve: "sudo -u akoe akoe ack-gap wa-me 2".into(),
                asks: false,
                what: AttentionWhat::Receipt {
                    gap: p("2"),
                    interval: gap(),
                    until: ts(),
                },
            },
        ],
        changed_at: Some(ts()),
    });
    round(ConfigShowAnswer {
        accounts: vec![AccountConfig {
            account: p("mail-me"),
            network: akoe_model::Network::Mail,
            scopes: vec![mail_scope()],
            rooms_seen: vec![RoomMode {
                room: Room::mail_label("owner@example.org", "Suppliers"),
                mode: AttentionMode::All,
            }],
            unsupported_threads: vec![],
            senders: vec![p("crop-warden")],
            replies: true,
            cannot_report: vec!["a mail deleted from the server is no longer read".into()],
            acknowledged_gaps: vec![],
        }],
    });
    round(ConfigSourcesAnswer {
        sources: vec![
            serde_json::json!({"provider": "mail-me", "account": "mail-me", "scope": "all"}),
        ],
        private_sources: vec!["mail-me".into()],
        fallback_sources: serde_json::json!({"me": ["mail-me"]}),
        providers: serde_json::json!({"me": [{"provider": "custom-status"}]}),
        rooms_seen: vec![RoomSeen {
            room: p("slack:T024BE7LD/C0123ABCD"),
            accounts: vec![p("slack-ag")],
        }],
    });
}

#[test]
fn every_send_and_admin_answer_round_trips() {
    round(ReplyAnswer {
        outcome: Outcome::Accepted,
        operation: Some(OperationNumber(7)),
        note: None,
    });
    let sent = SendAnswer {
        operation: Some(OperationNumber(41)),
        key: p("lead-12-outreach-1"),
        outcome: Outcome::Accepted,
        accepted_at: Some(p("2026-10-13T14:02:11Z")),
        attempted_now: true,
        conversation: Some(p("k9")),
        note: None,
    };
    // §FS-interfaces.4.1's example, field for field.
    assert_eq!(
        serde_json::to_value(&sent).unwrap(),
        serde_json::json!({"operation": 41, "key": "lead-12-outreach-1", "outcome": "accepted",
            "accepted_at": "2026-10-13T14:02:11Z", "attempted_now": true, "conversation": "k9"})
    );
    round(sent);
    // §AR-rpc.2.5: a new mail a restore holds names no operation and no conversation.
    let held = SendAnswer {
        operation: None,
        key: p("lead-12-outreach-2"),
        outcome: Outcome::Unknown,
        accepted_at: None,
        attempted_now: false,
        conversation: None,
        note: Some("restored from a copy of 2026-10-12".into()),
    };
    let json = serde_json::to_value(&held).unwrap();
    assert_eq!(
        (json["operation"].is_null(), json["conversation"].is_null()),
        (true, true)
    );
    assert_eq!(held.exit_code(), 6);
    round(held);
    round(Done {});
    round(PairAnswer {
        account: p("mail-me"),
        identity: p("owner@example.org"),
        scope: mail_scope(),
    });
    round(UnitDone {
        account: p("wa-me"),
        unit: p("15550142@s.whatsapp.net~3"),
    });
    round(ResetIdentityAnswer {
        account: p("mail-me"),
        epoch: akoe_model::IdentityEpoch::FIRST.next(),
    });
    round(FilesAnswer {
        files: vec!["/var/backups/akoe/mail-me.sqlite".into()],
    });
    round(ReloadAnswer {
        started: vec![p("mail-new")],
        stopped: vec![],
        changed: vec![p("mail-me")],
    });
}

#[test]
fn pair_progress_and_replies_round_trip() {
    use akoe_rpc::frame::{ClientLine, StreamLine};
    let lines: Vec<StreamLine<PairProgress, PairAnswer>> = vec![
        StreamLine::Progress(PairProgress::Prompt {
            question: "IMAP password".into(),
            secret: true,
        }),
        StreamLine::Progress(PairProgress::Choice(Choice {
            topic: "mail scope".into(),
            options: vec![ChoiceOption {
                id: "filtered".into(),
                label: MailSelection::Filtered.describe(Some(p("2026-11-05"))),
                leaves_out: Some("list and bulk mail".into()),
                preselected: true,
            }],
            multiple: false,
        })),
        StreamLine::Progress(PairProgress::Confirm {
            scope: mail_scope(),
            leaves_out: vec![],
        }),
        StreamLine::Ok(PairAnswer {
            account: p("mail-me"),
            identity: p("owner@example.org"),
            scope: mail_scope(),
        }),
    ];
    for l in lines {
        let s = serde_json::to_string(&l).unwrap();
        assert_eq!(
            serde_json::from_str::<StreamLine<PairProgress, PairAnswer>>(&s).unwrap(),
            l
        );
    }
    let reply = ClientLine::Answer(PairReply::Chosen {
        ids: vec!["filtered".into()],
    });
    let s = serde_json::to_string(&reply).unwrap();
    assert_eq!(
        s,
        "{\"answer\":{\"kind\":\"chosen\",\"ids\":[\"filtered\"]}}"
    );
    assert_eq!(
        serde_json::from_str::<ClientLine<PairReply>>(&s).unwrap(),
        reply
    );
}

#[test]
fn exits_follow_the_answer() {
    // §FS-interfaces.4.3: an unknown with no finding exits 6; found not-sent exits 3.
    let held = OperationAnswer::Held(RestoreHold {
        operation: None,
        outcome: Outcome::Unknown,
        note: String::new(),
        copy: p("2026-10-12"),
    });
    assert_eq!(held.exit_code(), 6);
    let quiet = WaitAnswer {
        cursor: Cursor("c:1".into()),
        conversations: vec![],
        inbound: false,
        incomparable: false,
    };
    assert_eq!(quiet.exit_code(), 75);
    assert_eq!(
        WaitAnswer {
            incomparable: true,
            ..quiet
        }
        .exit_code(),
        0
    );
}

#[test]
fn a_finding_sits_in_the_operation_beside_its_evidence() {
    // §FS-sending.3's example: `"outcome": "unknown", "finding": "sent"`.
    let ts = || p("2026-12-05T09:12:00Z");
    let found = OperationView {
        number: OperationNumber(10),
        kind: OperationKind::Reply,
        state: OperationState::Unknown,
        outcome: Some(Outcome::Unknown),
        key: None,
        as_project: None,
        conversation: p("k1"),
        finding: Some(FindingView {
            finding: akoe_model::Finding::Sent,
            at: ts(),
            by_uid: 1000,
        }),
        evidence: vec![p("<akoe.10.3f9c@example.org>")],
        admitted_at: ts(),
        attempted_at: Some(ts()),
        outcome_at: Some(ts()),
        native_id: Some(p("<akoe.10.3f9c@example.org>")),
        network_id: None,
        note: None,
    };
    let json = serde_json::to_value(&found).unwrap();
    assert_eq!(json["outcome"], "unknown");
    assert_eq!(json["finding"], "sent");
    assert_eq!(json["found_at"], "2026-12-05T09:12:00Z");
    assert_eq!(json["found_by_uid"], 1000);
    assert_eq!(json["evidence"][0], "<akoe.10.3f9c@example.org>");
    round(OperationAnswer::Recorded(Box::new(found.clone())));
    let bare = OperationView {
        finding: None,
        evidence: vec![],
        ..found
    };
    let json = serde_json::to_value(&bare).unwrap();
    assert!(json.get("finding").is_none() && json.get("evidence").is_none());
    round(OperationAnswer::Recorded(Box::new(bare)));
}
