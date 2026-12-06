//! `akoe config sources` on the generated ten-source fixture, printed by the
//! built `akoed` after its fake accounts have seen rooms
//! (§FS-interfaces.2.3, §FS-interfaces.2.3.1, §FS-privacy.5.1).
//!
//! The fixture is `akoe-config`'s: six accounts, the owner's mail, WhatsApp
//! and Signal, the organization's Slack and Discord, and the organization's
//! WhatsApp split between two projects and its direct chats. Every account is
//! on the fake network. Every name, address and number is synthetic
//! (§FS-privacy.3).

use std::time::{Duration, Instant};

use akoe_config::fixture;
use serde_json::{Value, json};

use crate::programs::{Ran, Session, command};

const WA_ME_GROUP: &str = "120363000000000010@g.us";
const CROP_GROUP: &str = "120363000000000021@g.us";
const SLACK_CHANNEL: &str = "slack:T024BE7LD/C0123ABCD";
const DISCORD_CHANNEL: &str = "discord:7/42";

/// The ten-source daemon, every account on the fake network, not started.
fn ten_sources() -> Session {
    let s = Session::with(fixture::MAIN, &fixture::ACCOUNTS);
    for (account, _) in fixture::ACCOUNTS {
        s.d.fake(account).unwrap();
    }
    s
}

fn message(id: &str, author: &str, name: &str, words: &str) -> Value {
    json!({
        "native_id": id,
        "author": author,
        "author_name": name,
        "sent_at": "2026-12-01T08:00:00Z",
        "words": words,
        "attachments": {"kind": "known", "files": []},
        "addressing": {"mentions": []},
    })
}

/// Bo writes in a WhatsApp group the keeper of `account` hears.
fn group_message(s: &Session, account: &str, group: &str) {
    let fake = s.d.fake(account).unwrap();
    command(&fake, json!({"do": "keep-open", "open": true}));
    for kind in ["answer", "catch-up"] {
        command(&fake, json!({"do": "step", "step": {"kind": kind}}));
    }
    let venue = json!({"kind": "stream", "id": group, "room": format!("whatsapp:{group}")});
    let said = message("m1", "+15550151", "Bo", "Is the projector booked?");
    command(
        &fake,
        json!({"do": "step", "step": {"kind": "deliver", "venue": venue, "message": said}}),
    );
}

/// A channel conversation every read of `account` finds.
fn channel(s: &Session, account: &str, room: &str, author: &str) {
    let fake = s.d.fake(account).unwrap();
    let id = room.split_once(':').unwrap().1;
    let venue = json!({"kind": "stream", "id": id, "room": room});
    let said = message("1764576000.000100", author, "Cy", "Standup moved to ten.");
    command(
        &fake,
        json!({"do": "mailbox", "conversation": {"venue": venue, "messages": [said]}}),
    );
}

/// `akoe config sources`: exit 0, and its bytes.
fn sources(s: &Session) -> Ran {
    let ran = s.akoe(&["config", "sources"]);
    assert_eq!(ran.code, 0, "{ran:?}");
    ran
}

/// `akoe-forge messages` on `provider`'s block, as ephor's refresh runs it.
fn refresh(s: &Session, provider: &str, account: &str, scope: &str) {
    let block = json!({"provider": provider, "command": "/usr/bin/akoe-forge",
                       "account": account, "scope": scope, "timeout_seconds": 60});
    let request = akoe_testkit::ephor::messages(&block, "");
    let ran = s.forge("messages", &request);
    assert_eq!(ran.code, 0, "{provider}: {ran:?}");
}

#[test]
fn the_ten_sources_print_what_the_fixture_expects_and_again_the_same_bytes() {
    // §FS-interfaces.2.3: the blocks, the private list, the fallback claims, me's provider
    // and the rooms seen; an unrelated change prints the same bytes.
    let s = ten_sources().started();
    group_message(&s, "wa-me", WA_ME_GROUP);
    group_message(&s, "wa-org", CROP_GROUP);
    channel(&s, "slack-ag", SLACK_CHANNEL, "T024BE7LD/U0C0000CY");
    channel(&s, "discord-ag", DISCORD_CHANNEL, "100000000000000003");
    refresh(&s, "slack-ag-rooms", "slack-ag", "rooms");
    refresh(&s, "discord-ag-rooms", "discord-ag", "rooms");
    let until = Instant::now() + Duration::from_secs(10);
    let printed = loop {
        let ran = sources(&s);
        if ran.json()["rooms_seen"].as_array().map(Vec::len) == Some(4) {
            break ran;
        }
        assert!(Instant::now() < until, "the rooms were never seen: {ran:?}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let p = printed.json();
    let blocks = p["sources"].as_array().unwrap();
    let providers: Vec<&str> = blocks
        .iter()
        .map(|b| b["provider"].as_str().unwrap())
        .collect();
    assert_eq!(providers, fixture::PROVIDERS);
    let timeouts: Vec<u64> = blocks
        .iter()
        .map(|b| b["timeout_seconds"].as_u64().unwrap())
        .collect();
    assert_eq!(timeouts, [60, 30, 30, 30, 60, 60, 60, 30, 30, 30]);
    for b in blocks {
        assert_eq!(b["command"], json!("/usr/bin/akoe-forge"), "{b}");
    }
    assert_eq!(
        blocks[2],
        json!({"provider": "wa-me-rooms", "command": "/usr/bin/akoe-forge", "account": "wa-me",
               "scope": "rooms", "timeout_seconds": 30})
    );
    // The personal sources, and each organization account's direct scope.
    assert_eq!(
        p["private_sources"],
        json!([
            "mail-me",
            "wa-me-direct",
            "wa-me-rooms",
            "signal-me",
            "slack-ag-direct",
            "wa-org-direct"
        ])
    );
    assert_eq!(
        p["fallback_sources"],
        json!({
            "me": ["mail-me", "wa-me-direct", "wa-me-rooms", "signal-me", "slack-ag-direct",
                   "wa-org-direct"],
            "crop-warden": ["wa-org-crop"],
            "rhei": ["wa-org-rhei"],
        })
    );
    assert_eq!(
        p["providers"],
        json!({"me": [{"provider": "custom-status", "command": "akoe attention",
                       "format": "answer"}]})
    );
    assert_eq!(
        p["rooms_seen"],
        json!([
            {"room": DISCORD_CHANNEL, "accounts": ["discord-ag"]},
            {"room": SLACK_CHANNEL, "accounts": ["slack-ag"]},
            {"room": format!("whatsapp:{WA_ME_GROUP}"), "accounts": ["wa-me"]},
            {"room": format!("whatsapp:{CROP_GROUP}"), "accounts": ["wa-org"]},
        ])
    );
    // An unrelated change: a new sender, a new quota, an eleventh source.
    let main = fixture::MAIN.replace("\"wa-org\"]", "\"wa-org\", \"mail-small\"]");
    let mail_me = fixture::MAIL_ME.replace(r#"["rhei"]"#, r#"["rhei", "crop-warden"]"#);
    let wa_me = fixture::WA_ME.replace("quota = \"2 GiB\"", "quota = \"4 GiB\"");
    let small = fixture::MAIL_ME.replace("provider = \"mail-me\"", "provider = \"mail-small\"");
    let mut accounts = fixture::ACCOUNTS.to_vec();
    accounts[0].1 = &mail_me;
    accounts[1].1 = &wa_me;
    accounts.push(("mail-small", &small));
    s.d.write_config(&main, &accounts).unwrap();
    let reload = s.akoe(&["reload"]);
    assert_eq!(reload.code, 0, "{reload:?}");
    let again = sources(&s);
    let after = again.json();
    let old: Vec<String> = blocks.iter().map(Value::to_string).collect();
    let new: Vec<String> = after["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    assert_eq!(new[..10], old[..], "every existing block is byte-identical");
    assert_eq!(new.len(), 11);
    // Printing again with nothing changed gives the same bytes.
    assert_eq!(sources(&s).out, again.out);
    // Taking the new account away again gives the first printing's bytes.
    s.d.write_config(fixture::MAIN, &fixture::ACCOUNTS).unwrap();
    assert_eq!(s.akoe(&["reload"]).code, 0);
    assert_eq!(sources(&s).out, printed.out);
}
