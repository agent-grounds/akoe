//! A keeper account of the fake network, `wa-me`, killed while a message is
//! received and not yet committed, and killed while a reply is mid-submission:
//! the network delivers the message again and it is in the record once; the
//! reply is `unknown`, the restarted keeper holds no lease until its session
//! catches up, and meanwhile ephor's replay still gets its recorded outcome
//! while a new reply is refused (§FS-record.3.5, §FS-record.3.2,
//! §FS-sending.2, §FS-sending.5.6, §FS-sending.9).

use akoe_testkit::{Akoed, FakeAccount};
use serde_json::{Value, json};

use super::{
    KILL_AT, Run, command, died, eventually, forge_messages, forge_reply, main_config, operation,
    records, scene,
};

/// `wa-me`: the owner's WhatsApp, on the fake network.
const WA_ME: &str = r#"network = "whatsapp"
identity = "+15550100"

[[scope]]
provider = "wa-me"
selection = "both"
"#;

/// Ana's chat.
const ANA: &str = "15550142@s.whatsapp.net";

/// The fake session stays open and waits for steps.
fn keep_open() -> Value {
    json!({"do": "keep-open", "open": true})
}

fn step(step: Value) -> Value {
    json!({"do": "step", "step": step})
}

/// The network's answer on the receiving connection, and its catch-up.
fn sync() -> [Value; 2] {
    [
        step(json!({"kind": "answer"})),
        step(json!({"kind": "catch-up"})),
    ]
}

/// Ana's message `id` saying `words`, delivered to her chat.
fn from_ana(id: &str, at: &str, words: &str) -> Value {
    let message = json!({
        "native_id": id,
        "author": "+15550142",
        "author_name": "Ana",
        "sent_at": at,
        "words": words,
        "attachments": {"kind": "known", "files": []},
        "addressing": {"mentions": []},
    });
    step(json!({"kind": "deliver", "venue": {"kind": "stream", "id": ANA}, "message": message}))
}

fn keeper() -> (Akoed, FakeAccount) {
    let d = Akoed::new().expect("the test binaries are built");
    let main = main_config("wa-me", "whatsapp", "+15550100");
    d.write_config(&main, &[("wa-me", WA_ME)]).unwrap();
    let fake = d.fake("wa-me").unwrap();
    command(&fake, keep_open());
    (d, fake)
}

/// `messages` once it answers with a unit holding `n` messages.
fn answered(d: &Akoed, n: usize) -> Run {
    eventually("an answer", || {
        let run = forge_messages(d, "wa-me");
        let len = run.out[0]["threads"][0]["messages"]
            .as_array()
            .map(Vec::len);
        (run.code == 0 && len == Some(n)).then_some(run)
    })
}

#[test]
fn a_message_received_and_killed_before_its_commit_is_delivered_again() {
    // §FS-record.3.5's example: killed in memory, in the record after the restart.
    let (mut d, fake) = keeper();
    let [answer, catch_up] = sync();
    for c in [
        answer,
        catch_up,
        from_ana("m1", "2026-12-01T08:00:00Z", "Free on Sunday?"),
    ] {
        command(&fake, c);
    }
    let point = "after-receive-before-commit";
    d.spawn(&[(KILL_AT, point)]).unwrap();
    died(&mut d, point);
    assert_eq!(
        records(&fake, "ack").len(),
        0,
        "nothing acknowledged before its commit"
    );
    d.start().unwrap();
    let read = answered(&d, 1);
    let unit = &read.out[0];
    assert_eq!(unit["id"], format!("{ANA}~1"), "{read:?}");
    let message = &unit["threads"][0]["messages"][0];
    assert_eq!(
        (&message["text"], &message["mine"]),
        (&json!("Free on Sunday?"), &json!(false))
    );
    assert_eq!(
        records(&fake, "ack").len(),
        1,
        "acknowledged once, after its commit"
    );
    // §FS-record.5: receiving it twice sent nothing a contact could see.
    assert!(records(&fake, "visible").is_empty());
    assert_eq!(fake.submissions().unwrap(), 0);
}

#[test]
fn a_reply_killed_mid_submission_is_unknown_and_the_keeper_earns_its_lease_again() {
    // §FS-sending.2, §FS-record.3.2: unknown on boot, and no lease until a sync.
    let (mut d, fake) = keeper();
    let [answer, catch_up] = sync();
    for c in [
        answer,
        catch_up,
        from_ana("m1", "2026-12-01T08:00:00Z", "Is Friday good?"),
    ] {
        command(&fake, c);
    }
    d.start().unwrap();
    let target = answered(&d, 1).out[0]["threads"][0]["reply"].clone();
    assert!(target.is_object(), "the episode is live");
    d.stop().unwrap();
    d.start_with(&[(KILL_AT, "after-submit")]).unwrap();
    answered(&d, 1);
    let killed = forge_reply(&d, "wa-me", &target, "Yes, Friday works");
    assert_eq!(killed.code, 69, "{killed:?}");
    died(&mut d, "after-submit");
    assert_eq!(fake.submissions().unwrap(), 1);
    // The link is down when akoed comes back: nothing answers on its connection.
    scene(&fake, &[keep_open()]);
    d.start().unwrap();
    let op = operation(&d, "wa-me", &["1"]);
    assert_eq!(
        (op.code, &op.out["outcome"]),
        (6, &json!("unknown")),
        "{op:?}"
    );
    let stale = forge_messages(&d, "wa-me");
    assert_eq!(stale.code, 1, "{stale:?}");
    assert!(
        stale
            .err
            .contains("wa-me: cannot vouch: the session has not caught up"),
        "{stale:?}"
    );
    // §FS-sending.5.6's example: the lookup needs no lease; anything new is refused.
    let replay = forge_reply(&d, "wa-me", &target, "Yes, Friday works");
    let unknown = json!({"status": "unknown", "note":
        "wa-me: operation 1 may have reached the network; resolve it with akoe resolve"});
    assert_eq!((replay.code, &replay.out), (0, &unknown), "{replay:?}");
    let late = forge_reply(&d, "wa-me", &target, "Running late");
    let refused = json!({"status": "refused", "note":
        "wa-me: cannot vouch it has seen the newest messages; nothing sent"});
    assert_eq!((late.code, &late.out), (0, &refused), "{late:?}");
    for c in sync() {
        command(&fake, c);
    }
    let read = answered(&d, 1);
    assert_eq!(
        read.out[0]["threads"][0]["messages"][0]["text"],
        "Is Friday good?"
    );
    let replay = forge_reply(&d, "wa-me", &target, "Yes, Friday works");
    assert_eq!((replay.code, &replay.out), (0, &unknown), "{replay:?}");
    assert_eq!(
        fake.submissions().unwrap(),
        1,
        "§FS-sending.9: never resubmitted"
    );
}
