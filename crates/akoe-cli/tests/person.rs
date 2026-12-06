//! A person's commands go to the admin socket, each request as `akoed` reads
//! it, and print the answer for the person (§FS-interfaces.7, §AR-rpc.2.2).

mod common;

use akoe_model::scope::{LabelSelection, MailScope, MailSelection, NetworkScope, ScopeVersion};
use akoe_model::{Finding, GapId, IdentityEpoch, OperationNumber, Scope};
use akoe_rpc::answer_admin::{
    Choice, ChoiceOption, FilesAnswer, PairAnswer, PairProgress, PairReply, ReloadAnswer,
    ResetIdentityAnswer, UnitDone,
};
use akoe_rpc::request::{
    AckGapRequest, BackupRequest, PurgeRequest, ReleaseRestoreRequest, ReloadRequest,
    ResetIdentityRequest, ResolveRequest, RestoreRequest, RetireRequest, UnitTarget,
};
use akoe_rpc::views::Done;
use akoe_rpc::{ErrorCode, Request, RpcError, Socket};
use akoe_testkit::stub::{PairScript, StubDaemon};
use common::{akoe, akoe_with, p};
use serde_json::json;

fn unit_done(unit: &str) -> UnitDone {
    UnitDone {
        account: p("wa-me"),
        unit: p(unit),
    }
}

#[test]
fn retire_takes_a_row_key_unparsed_or_an_account_and_a_unit() {
    // §FS-interfaces.7's example.
    let stub = StubDaemon::start().unwrap();
    stub.ok::<RetireRequest>(unit_done("15550142@s.whatsapp.net~3"));
    let run = akoe(
        &["retire", "wa-me-direct:15550142@s.whatsapp.net~3"],
        stub.path(),
    );
    assert_eq!(run.code, 0, "{run:?}");
    assert_eq!(
        run.json(),
        json!({"account": "wa-me", "unit": "15550142@s.whatsapp.net~3"})
    );
    stub.ok::<PurgeRequest>(unit_done("k1"));
    assert_eq!(akoe(&["purge", "mail-me", "k1"], stub.path()).code, 0);
    let received = stub.received();
    assert!(received.iter().all(|r| r.socket == Socket::Admin));
    assert_eq!(
        received[0].request,
        Some(Request::Retire(RetireRequest {
            target: UnitTarget::Row {
                row: "wa-me-direct:15550142@s.whatsapp.net~3".into()
            }
        }))
    );
    assert_eq!(
        received[1].request,
        Some(Request::Purge(PurgeRequest {
            target: UnitTarget::Unit {
                account: p("mail-me"),
                unit: p("k1")
            }
        }))
    );
}

#[test]
fn every_other_command_sends_what_akoed_reads() {
    let stub = StubDaemon::start().unwrap();
    let copy = tempfile::tempdir().unwrap();
    stub.ok::<ResolveRequest>(Done {});
    stub.ok::<AckGapRequest>(Done {});
    stub.ok::<ResetIdentityRequest>(ResetIdentityAnswer {
        account: p("wa-me"),
        epoch: IdentityEpoch::new(2).unwrap(),
    });
    stub.ok::<BackupRequest>(FilesAnswer {
        files: vec![copy.path().join("mail-me.sqlite")],
    });
    stub.ok::<RestoreRequest>(FilesAnswer { files: vec![] });
    stub.ok::<ReleaseRestoreRequest>(Done {});
    stub.ok::<ReloadRequest>(ReloadAnswer::default());
    let dir = copy.path().to_str().unwrap();
    for args in [
        &["resolve", "mail-me", "10", "sent"][..],
        &["ack-gap", "wa-me", "3", "--receipt", "7"],
        &["reset-identity", "wa-me"],
        &["backup", dir],
        &["restore", dir],
        &["release-restore", "mail-me"],
        &["reload"],
    ] {
        // reset-identity asks for the account's name again (§FS-names.4.3).
        let run = akoe_with(args, stub.path(), "wa-me\n", &[]);
        assert_eq!(run.code, 0, "{args:?}: {run:?}");
        run.json();
    }
    let requests = stub.requests();
    assert_eq!(
        requests[0],
        Request::Resolve(ResolveRequest {
            account: p("mail-me"),
            operation: OperationNumber(10),
            finding: Finding::Sent,
        })
    );
    assert_eq!(
        requests[1],
        Request::AckGap(AckGapRequest {
            account: p("wa-me"),
            gap: GapId(3),
            receipt_days: Some(7),
        })
    );
    assert_eq!(
        requests[3],
        Request::Backup(BackupRequest {
            directory: copy.path().into()
        })
    );
    assert!(stub.received().iter().all(|r| r.socket == Socket::Admin));
}

#[test]
fn reset_identity_asks_for_the_account_name_again() {
    // §FS-names.4.3: the name is typed again before anything is sent.
    let stub = StubDaemon::start().unwrap();
    for typed in ["wa-mee\n", ""] {
        let run = akoe_with(&["reset-identity", "wa-me"], stub.path(), typed, &[]);
        assert_eq!(run.code, 2, "{run:?}");
        assert!(
            run.stderr.contains("not confirmed; nothing changed"),
            "{run:?}"
        );
    }
    assert!(stub.requests().is_empty(), "nothing reached akoed");
}

#[test]
fn a_relative_directory_is_made_absolute_for_akoed() {
    let stub = StubDaemon::start().unwrap();
    stub.ok::<BackupRequest>(FilesAnswer { files: vec![] });
    let run = akoe(&["backup", "copies/today"], stub.path());
    assert_eq!(run.code, 0, "{run:?}");
    let Request::Backup(b) = &stub.requests()[0] else {
        panic!()
    };
    assert!(
        b.directory.is_absolute() && b.directory.ends_with("copies/today"),
        "{b:?}"
    );
}

fn mail_scope() -> Scope {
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
            excluded_senders: vec![],
            labels: LabelSelection::Any,
        }),
    }
}

fn option(id: &str, preselected: bool) -> ChoiceOption {
    ChoiceOption {
        id: id.into(),
        label: id.into(),
        leaves_out: None,
        preselected,
    }
}

#[test]
fn pair_answers_each_prompt_from_the_person_and_prints_the_confirmed_scope() {
    let stub = StubDaemon::start().unwrap();
    stub.pair(PairScript {
        steps: vec![
            PairProgress::Prompt {
                question: "IMAP password for owner@example.org:".into(),
                secret: true,
            },
            PairProgress::Choice(Choice {
                topic: "folders".into(),
                options: vec![
                    option("INBOX", true),
                    option("Sent", true),
                    option("Archive", false),
                ],
                multiple: true,
            }),
            PairProgress::Choice(Choice {
                topic: "mail scope".into(),
                options: vec![option("filtered", true), option("all-delivered", false)],
                multiple: false,
            }),
            PairProgress::Confirm {
                scope: mail_scope(),
                leaves_out: vec!["Drafts".into()],
            },
        ],
        end: Ok(PairAnswer {
            account: p("mail-me"),
            identity: p("owner@example.org"),
            scope: mail_scope(),
        }),
    });
    // The second choice is first answered with two options, then with one.
    let input = "correct horse\n1, 2 Archive\nfiltered all-delivered\n2\ny\n";
    let run = akoe_with(&["pair", "mail-me"], stub.path(), input, &[]);
    assert_eq!(run.code, 0, "{run:?}");
    assert_eq!(run.json()["identity"], "owner@example.org");
    assert!(run.stderr.contains("It leaves out: Drafts"), "{run:?}");
    assert!(!run.stdout.contains("correct horse") && !run.stderr.contains("correct horse"));
    assert_eq!(
        stub.pair_replies(),
        [
            PairReply::Text {
                text: "correct horse".into()
            },
            PairReply::Chosen {
                ids: vec!["INBOX".into(), "Sent".into(), "Archive".into()]
            },
            PairReply::Chosen {
                ids: vec!["all-delivered".into()]
            },
            PairReply::Confirm { yes: true },
        ]
    );
}

#[test]
fn a_pairing_the_person_does_not_confirm_ends_as_akoed_says() {
    let stub = StubDaemon::start().unwrap();
    stub.pair(PairScript {
        steps: vec![PairProgress::Confirm {
            scope: mail_scope(),
            leaves_out: vec![],
        }],
        end: Err(RpcError::new(
            ErrorCode::Refused,
            "the scope was not confirmed; nothing changed",
        )),
    });
    let run = akoe_with(&["pair", "mail-me"], stub.path(), "\n", &[]);
    assert_eq!(run.code, 2, "{run:?}");
    assert_eq!(stub.pair_replies(), [PairReply::Confirm { yes: false }]);
    assert!(
        run.stderr
            .ends_with("mail-me: refused: the scope was not confirmed; nothing changed\n")
    );
}
