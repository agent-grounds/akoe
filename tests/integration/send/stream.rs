//! A reply on a keeper's stream through `akoe-forge`: once accepted, Akoe's
//! own message is placed by the cutter in the transaction that records the
//! outcome, read as the read path reads the stream, so it joins the episode
//! it answered (§AR-ledger.3, §AR-overview.4.1, §AR-networks.3).

use std::time::{Duration, Instant};

use akoe_rpc::answer_read::MessagesAnswer;
use akoe_rpc::request::MessagesRequest;
use akoe_testkit::{Akoed, FakeAccount};
use serde_json::{Value, json};

use super::stdout_json;
use crate::script::{chat, direct, send, step};

const MAIN: &str = r#"accounts = ["wa-me"]

[identities]
whatsapp = ["+15550100"]
"#;

const WA_ME: &str = r#"network = "whatsapp"
identity = "+15550100"

[[scope]]
provider = "wa-me"
selection = "both"
"#;

const ANA: &str = "15550142@s.whatsapp.net";

fn messages(d: &Akoed) -> Option<MessagesAnswer> {
    d.client()
        .call(MessagesRequest {
            account: "wa-me".parse().unwrap(),
            scope: "all".parse().unwrap(),
        })
        .ok()
}

/// Waits until `messages` answers and `done` holds of the answer.
fn answer_until(d: &Akoed, done: impl Fn(&MessagesAnswer) -> bool) -> MessagesAnswer {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match messages(d) {
            Some(a) if done(&a) => return a,
            other if Instant::now() > until => panic!("never answered as asked: {other:?}"),
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// `akoe-forge reply` on `wa-me`: exit code and stdout as JSON.
fn forge_reply(d: &Akoed, target: Value, text: &str) -> (i32, Value) {
    let request = json!({
        "config": {"provider": "wa-me", "command": "akoe-forge",
                   "account": "wa-me", "scope": "all"},
        "target": target,
        "text": text,
    });
    let out = d.forge(&["reply"], &request.to_string()).unwrap();
    (out.status.code().unwrap_or(-1), stdout_json(&out))
}

fn keeper() -> (Akoed, FakeAccount) {
    let d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("wa-me", WA_ME)]).unwrap();
    let fake = d.fake("wa-me").unwrap();
    send(&fake, json!({"do": "keep-open", "open": true}));
    (d, fake)
}

#[test]
fn an_accepted_reply_on_a_stream_joins_the_episode_it_answered() {
    // §AR-ledger.3 step 3: the own message is cut in the Record transaction.
    let (mut d, fake) = keeper();
    d.start().unwrap();
    send(&fake, step(json!({"kind": "answer"})));
    send(&fake, step(json!({"kind": "catch-up"})));
    let asked = chat(
        "m1",
        "+15550142",
        "Ana",
        "2026-12-01T08:00:00Z",
        "Two sacks?",
    );
    send(
        &fake,
        step(json!({"kind": "deliver", "venue": direct(ANA), "message": asked})),
    );
    let answer = answer_until(&d, |a| a.units.len() == 1);
    let target = answer.units[0].reply.expect("the episode is live");
    assert_eq!(
        forge_reply(&d, target.to_value(), "Yes, two."),
        (0, json!({"status": "accepted"}))
    );
    assert_eq!(fake.submissions().unwrap(), 1);
    let answer = answer_until(&d, |a| a.units.iter().any(|u| u.messages.len() == 2));
    assert_eq!(answer.units.len(), 1, "{answer:?}");
    let unit = &answer.units[0];
    assert_eq!(unit.id.to_string(), format!("{ANA}~1"));
    let own = &unit.messages[1];
    assert!(own.mine, "{own:?}");
    assert_eq!(own.text, "Yes, two.");
    d.stop().unwrap();
    assert!(d.log().contains("own message cut"), "{}", d.log());
}
