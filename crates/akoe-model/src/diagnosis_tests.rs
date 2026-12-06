//! Every diagnosis the specs spell out, rendered as they spell it
//! (§AR-rpc.3, §AR-forge.3, §AR-forge.6, §FS-interfaces.3.2).

use super::*;
use crate::name::AccountName;
use crate::time::Interval;

fn acct(s: &str) -> AccountName {
    s.parse().unwrap()
}

fn p(s: &str) -> PersonId {
    s.parse().unwrap()
}

fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

#[test]
fn a_key_conflict_as_akoe_send_prints_it() {
    // §AR-rpc.3's example.
    let r = Refusal::KeyConflict {
        key: "lead-12-outreach-1".parse().unwrap(),
        operation: OperationNumber(41),
        differs: PayloadPart::Body,
    };
    assert_eq!(
        refused_line(&acct("mail-sourcing"), &r),
        "mail-sourcing: refused: key lead-12-outreach-1 is operation 41 with a different body"
    );
    assert_eq!(r.operation(), Some(OperationNumber(41)));
}

#[test]
fn reply_notes_as_akoe_forge_prints_them() {
    // §AR-rpc.3, §AR-forge.3, §FS-interfaces.3.2 and §AR-testing.6's examples.
    assert_eq!(
        refused_note(&acct("slack-ag"), Refusal::CannotSend),
        "slack-ag: this account cannot send; nothing sent"
    );
    assert_eq!(
        refused_note(&acct("wa-me"), Refusal::CannotVouchNewest),
        "wa-me: cannot vouch it has seen the newest messages; nothing sent"
    );
    let blocked = Refusal::Blocked {
        operation: OperationNumber(10),
        attempting: false,
    };
    assert_eq!(
        refused_note(&acct("mail-me"), &blocked),
        "mail-me: blocked: operation 10 may have been accepted; nothing sent"
    );
    assert_eq!(blocked.word(), "blocked");
    let stale = Refusal::Stale(StaleCause::Message {
        author: p("orders@supplier.example.org"),
        unit: None,
        at: t("2026-10-07T10:00:00Z"),
        words: Some("€1,000".into()),
    });
    assert_eq!(
        refused_note(&acct("mail-me"), &stale),
        "mail-me: stale: newer message from orders@supplier.example.org: \"€1,000\"; nothing sent"
    );
    assert!(Refusal::CannotVouchNewest.is_cannot_vouch() && !stale.is_cannot_vouch());
    assert_eq!(stale.word(), "stale");
}

#[test]
fn a_stale_refusal_names_what_moved_and_its_unit() {
    // §FS-sending.5.3's example: an edit in ~3, not the lunch message in ~4.
    let unit: UnitKey = "15550142@s.whatsapp.net~3".parse().unwrap();
    let edit = Refusal::Stale(StaleCause::Revision {
        author: p("+15550142"),
        unit: Some(unit.clone()),
        at: t("2026-12-05T09:00:00Z"),
        words: Some("€1,000".into()),
    });
    assert_eq!(
        line(&acct("wa-me"), &edit),
        "wa-me: stale: +15550142 edited a message in ~3: \"€1,000\""
    );
    let gone = StaleCause::Tombstone {
        author: p("+15550142"),
        unit: Some(unit),
        at: t("2026-12-05T09:00:00Z"),
        shown: "(message deleted)".into(),
    };
    assert_eq!(
        gone.to_string(),
        "+15550142 deleted a message in ~3 at 2026-12-05T09:00:00Z: \"(message deleted)\""
    );
    let unread = StaleCause::Message {
        author: p("orders@supplier.example.org"),
        unit: None,
        at: t("2026-10-07T10:00:00Z"),
        words: None,
    };
    assert_eq!(
        unread.to_string(),
        "newer message from orders@supplier.example.org at 2026-10-07T10:00:00Z"
    );
    let typed = StaleCause::Accepted {
        operation: OperationNumber(8),
        words: Some("Can you deliver by Friday?".into()),
    };
    assert_eq!(
        typed.to_string(),
        "operation 8 was accepted: \"Can you deliver by Friday?\""
    );
    let merge = StaleCause::Merge {
        other: "k4".parse().unwrap(),
        found_at: t("2026-12-05T09:12:00Z"),
    };
    assert_eq!(
        merge.to_string(),
        "found to be one thread with k4 at 2026-12-05T09:12:00Z"
    );
}

#[test]
fn source_failures_as_the_specs_write_them() {
    // §FS-record.3.7, §FS-record.3.4, §FS-record.1.2 and §FS-record.4.3's examples.
    assert_eq!(
        line(&acct("wa-me"), CannotVouch::NoEvidence { seconds: 121 }),
        "wa-me: cannot vouch: no network evidence for 121s"
    );
    let gap = Interval {
        from: t("2026-03-01T08:00:00Z"),
        to: t("2026-03-03T09:00:00Z"),
    };
    assert_eq!(
        line(&acct("wa-me"), CannotVouch::Gap(gap)),
        "wa-me: messages between 2026-03-01T08:00Z and 2026-03-03T09:00Z cannot be recovered"
    );
    assert_eq!(
        line(
            &acct("mail-me"),
            CannotVouch::ReadIncomplete("read of Sent".into())
        ),
        "mail-me: read of Sent did not finish"
    );
    assert_eq!(
        line(
            &acct("wa-me"),
            CannotVouch::QuotaFull {
                bytes: 2_147_483_648
            }
        ),
        "wa-me: record quota 2147483648 bytes reached"
    );
}

#[test]
fn settle_lines_as_akoe_forge_prints_them() {
    // §AR-forge.6 and §FS-interfaces.1.3's examples.
    assert_eq!(
        settle_refused_line(&acct("wa-me"), SettleRefusal::Stream),
        "wa-me: refused: settle: a chat is never archived"
    );
    assert_eq!(
        settle_refused_line(&acct("mail-small"), SettleRefusal::NoArchiveFolder),
        "mail-small: refused: settle: no archive folder in this account's scope"
    );
    assert_eq!(
        settle_failed_line(&acct("mail-me"), "the connection reset"),
        "mail-me: settle failed: the connection reset"
    );
}

#[test]
fn unknown_notes_as_the_specs_write_them() {
    // §AR-forge.3 and §FS-record.2.3's examples.
    assert_eq!(
        line(
            &acct("mail-me"),
            UnknownNote::Operation(OperationNumber(10))
        ),
        "mail-me: operation 10 may have reached the network; resolve it with akoe resolve"
    );
    let restored = UnknownNote::Restored {
        account: acct("mail-me"),
        copy: "2026-10-12".parse().unwrap(),
    };
    assert_eq!(
        line(&acct("mail-me"), restored),
        "mail-me: restored from a copy of 2026-10-12; this reply may have gone out after the \
         copy; check what was sent since and run akoe release-restore mail-me"
    );
}
