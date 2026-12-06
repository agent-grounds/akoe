//! The follow-up an acceptance owes, the Sent filing of an ordinary IMAP
//! account, is done once by the pass after the acceptance and is not done
//! again across a restart; the message is never submitted twice
//! (§AR-ledger.3).

use serde_json::json;

use super::{akoe_send, daemon, eventually, records};

#[test]
fn an_acceptance_files_its_sent_copy_once_as_a_follow_up() {
    let (mut d, fake) = daemon();
    d.start().unwrap();
    let (code, out) = akoe_send(&d, "lead-20", "ana@example.com", "Seven sacks.");
    assert_eq!(code, 0, "{out}");
    eventually("the Sent filing", || {
        !records(&fake, "follow-up").is_empty()
    });
    let filed = records(&fake, "follow-up");
    assert_eq!(filed, vec![json!({"record": "follow-up", "operation": 1})]);
    d.restart().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(
        records(&fake, "follow-up").len(),
        1,
        "done, so not owed again"
    );
    assert_eq!(fake.submissions().unwrap(), 1);
}
