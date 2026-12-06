//! A representative session, and then `akoed`'s whole log scanned for every
//! word, subject, address, number, name, key and network id the session's
//! fixtures hold: one hit fails it (§FS-privacy.2.3, §FS-privacy.2.3.1).
//!
//! The session is the owner's mail account on the test kit's IMAP and SMTP
//! servers, the real mail adapter, and a WhatsApp account on the fake
//! network's keeper. It reads, replies, is refused stale, sends with a
//! subject, a copy and a label, settles, retires, acknowledges a gap and
//! reloads a configuration with a problem, through `akoe-forge` and `akoe`.
//! It is played at the default log level and again at `trace`.

use akoe_testkit::{Akoed, ImapConfig, Mail, Served, SmtpConfig, ephor};
use serde_json::{Value, json};

use super::Fixture;
use crate::programs::{Ran, command};

const MAIN: &str = r#"accounts = ["mail-me", "wa-me"]

[identities]
mail = ["owner@example.org"]
whatsapp = ["+15550100"]
"#;

const WA_ME: &str = r#"network = "whatsapp"
identity = "+15550100"
senders = ["rhei"]

[[scope]]
provider = "wa-me"
selection = "both"
"#;

/// The words the session's messages and sends carry.
const CONFIRM_SACKS: &str = "Can you confirm two sacks of Agria?";
const THANKS: &str = "Thanks, confirmed.";
const PRICE: &str = "The price is €1,000 for the whole lot.";
const MONDAY: &str = "Agreed, see you Monday.";
const THURSDAY: &str = "Thursday drop-off for the Agria?";
const SUNDAY: &str = "Are you free Sunday?";
const PROJECTOR: &str = "Who brings the projector?";
const PICNIC: &str = "Yes, picnic lunch.";
const TRAYS: &str = "Bring the seedling trays.";
const SATURDAY: &str = "Saturday instead?";

/// Everything the session's fixtures say; none of it may reach the log.
fn fixture() -> Fixture {
    Fixture {
        words: vec![
            CONFIRM_SACKS,
            THANKS,
            PRICE,
            MONDAY,
            THURSDAY,
            SUNDAY,
            PROJECTOR,
            PICNIC,
            TRAYS,
            SATURDAY,
        ],
        subjects: vec!["Seed potatoes", "Delivery window"],
        addresses: vec![
            "orders@supplier.example.org",
            "owner@example.org",
            "bo@example.com",
            "cy@example.com",
        ],
        numbers: vec![
            "+15550100",
            "+15550142",
            "+15550151",
            "15550142",
            "15550151",
        ],
        names: vec!["Ana", "Bo", "Cy", "Allotment"],
        ids: vec![
            "<o1@supplier.example.org>",
            "<o2@supplier.example.org>",
            "15550142@s.whatsapp.net",
            "120363000000000010@g.us",
            "120363000000000010",
            "whatsapp:120363000000000010@g.us",
            "3EB0C0FFEE01",
            "3EB0C0FFEE02",
            "mail:owner@example.org/label/suppliers",
        ],
        secrets: vec![
            "s3cr3t-app-pass",
            "lead-12-outreach-1",
            "wa-ana-1",
            "suppliers",
        ],
    }
}

/// The owner's mail on the peers and WhatsApp on the fake, not yet started.
fn world() -> (Akoed, Served) {
    let imap = ImapConfig {
        secret: "s3cr3t-app-pass".to_owned(),
        ..ImapConfig::default()
    };
    let smtp = SmtpConfig {
        secret: "s3cr3t-app-pass".to_owned(),
        ..SmtpConfig::default()
    };
    let peers = Served::start(imap, smtp);
    for (folder, validity) in [("INBOX", 7), ("Archive", 8), ("Sent", 9)] {
        peers.imap.create(folder, validity);
    }
    let d = Akoed::new().expect("the test binaries are built");
    let ca = d.home().join("ca.pem");
    std::fs::write(&ca, peers.ca.root_pem()).unwrap();
    let mail_me = format!(
        r#"network = "mail"
senders = ["crop-warden"]

[mail]
address = "owner@example.org"
imap = {{ host = "127.0.0.1", port = {}, tls = "implicit" }}
smtp = {{ host = "127.0.0.1", port = {}, tls = "implicit" }}
ca_file = "{}"

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#,
        peers.imap.port(),
        peers.smtp.port(),
        ca.display()
    );
    d.write_config(MAIN, &[("mail-me", &mail_me), ("wa-me", WA_ME)])
        .unwrap();
    let secrets = d.secrets_dir("mail-me");
    std::fs::create_dir_all(&secrets).unwrap();
    std::fs::write(secrets.join("secret"), "s3cr3t-app-pass\n").unwrap();
    (d, peers)
}

fn supplier(id: &str, date: &str, text: &str) -> Vec<u8> {
    Mail::new()
        .id(id)
        .from("Orders <orders@supplier.example.org>")
        .to("owner@example.org")
        .cc("bo@example.com")
        .subject("Seed potatoes")
        .date(date)
        .text(text)
        .build()
}

fn ran(d: &Akoed, args: &[&str], stdin: Option<&str>) -> Ran {
    Ran::of(d.akoe(args, stdin).unwrap())
}

fn forge(d: &Akoed, sub: &str, request: &Value) -> Ran {
    Ran::of(d.forge(&[sub], &request.to_string()).unwrap())
}

fn block(provider: &str) -> Value {
    ephor::source_block(provider, "/usr/bin/akoe-forge", provider, "all", 60)
}

/// The first conversation `akoe-forge messages` reports on `provider`.
fn first(d: &Akoed, provider: &str) -> Value {
    let read = forge(d, "messages", &ephor::messages(&block(provider), ""));
    assert_eq!(read.code, 0, "{read:?}");
    read.json()[0].clone()
}

fn step(fake: &akoe_testkit::FakeAccount, step: Value) {
    command(fake, json!({"do": "step", "step": step}));
}

fn chat(id: &str, author: &str, name: &str, at: &str, words: &str) -> Value {
    json!({"native_id": id, "author": author, "author_name": name, "sent_at": at,
           "words": words, "attachments": {"kind": "known", "files": []},
           "addressing": {"mentions": []}})
}

/// Plays the session; answers the log.
fn session(env: &[(&str, &str)]) -> String {
    let (mut d, peers) = world();
    let wa = d.fake("wa-me").unwrap();
    command(&wa, json!({"do": "keep-open", "open": true}));
    step(&wa, json!({"kind": "answer"}));
    step(&wa, json!({"kind": "catch-up"}));
    let ana = json!({"kind": "stream", "id": "15550142@s.whatsapp.net"});
    let group = json!({"kind": "stream", "id": "120363000000000010@g.us",
                       "room": "whatsapp:120363000000000010@g.us", "name": "Allotment"});
    let free = chat(
        "3EB0C0FFEE01",
        "+15550142",
        "Ana",
        "2026-12-01T08:00:00Z",
        SUNDAY,
    );
    step(
        &wa,
        json!({"kind": "deliver", "venue": ana, "message": free}),
    );
    let projector = chat(
        "3EB0C0FFEE02",
        "+15550151",
        "Bo",
        "2026-12-01T08:05:00Z",
        PROJECTOR,
    );
    step(
        &wa,
        json!({"kind": "deliver", "venue": group, "message": projector}),
    );
    let raw = supplier(
        "<o1@supplier.example.org>",
        "Tue, 01 Dec 2026 09:00:00 +0000",
        CONFIRM_SACKS,
    );
    peers.imap.deliver("INBOX", raw, "2026-12-01T09:00:00Z");
    d.start_with(env).unwrap();

    // Mail: read, reply, a stale reply, a send, the program commands, settle, retire.
    let k1 = first(&d, "mail-me");
    let reply = k1["threads"][0]["reply"].clone();
    let (b, r) = (block("mail-me"), &reply);
    let ok = forge(&d, "reply", &ephor::reply(&b, "", r, THANKS));
    assert_eq!(ok.json(), json!({"status": "accepted"}), "{ok:?}");
    let raw = supplier(
        "<o2@supplier.example.org>",
        "Wed, 02 Dec 2026 09:00:00 +0000",
        PRICE,
    );
    peers.imap.deliver("INBOX", raw, "2026-12-02T09:00:00Z");
    first(&d, "mail-me");
    let stale = forge(&d, "reply", &ephor::reply(&b, "", r, MONDAY));
    assert_eq!(stale.json()["status"], json!("refused"), "{stale:?}");
    let body = d.home().join("body.txt");
    std::fs::write(&body, THURSDAY).unwrap();
    let sent = ran(
        &d,
        &[
            "send",
            "--account",
            "mail-me",
            "--as",
            "crop-warden",
            "--key",
            "lead-12-outreach-1",
            "--to",
            "cy@example.com",
            "--cc",
            "bo@example.com",
            "--subject",
            "Delivery window",
            "--label",
            "suppliers",
            "--body-file",
            body.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(sent.code, 0, "{sent:?}");
    let k = sent.json()["conversation"].as_str().unwrap().to_owned();
    for args in [
        &["wait", "--account", "mail-me", "--after", ""][..],
        &["thread", "--account", "mail-me", "k1"],
        &["thread", "--account", "mail-me", &k],
        &[
            "operation",
            "--account",
            "mail-me",
            "--key",
            "lead-12-outreach-1",
        ],
    ] {
        let out = ran(&d, args, None);
        assert_eq!(out.code, 0, "{args:?}: {out:?}");
    }
    let settle = forge(&d, "settle", &ephor::settle(&b, "", "k1"));
    assert_eq!(settle.code, 0, "{settle:?}");
    assert_eq!(ran(&d, &["retire", "mail-me:k1"], None).code, 0);

    // WhatsApp: read, reply to Ana, a send, an edit, a gap and its acknowledgement.
    let wb = block("wa-me");
    let read = forge(&d, "messages", &ephor::messages(&wb, ""));
    assert_eq!(read.code, 0, "{read:?}");
    let episode = read
        .json()
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"].as_str().unwrap().starts_with("15550142@"))
        .cloned()
        .unwrap();
    let target = episode["threads"][0]["reply"].clone();
    let yes = forge(&d, "reply", &ephor::reply(&wb, "", &target, PICNIC));
    assert_eq!(yes.json()["status"], json!("accepted"), "{yes:?}");
    std::fs::write(&body, TRAYS).unwrap();
    let to_ana = ran(
        &d,
        &[
            "send",
            "--account",
            "wa-me",
            "--as",
            "rhei",
            "--key",
            "wa-ana-1",
            "--to",
            "15550142@s.whatsapp.net",
            "--body-file",
            body.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(to_ana.code, 0, "{to_ana:?}");
    step(
        &wa,
        json!({"kind": "edited", "message": "3EB0C0FFEE01",
        "words": SATURDAY, "at": "2026-12-01T08:10:00Z"}),
    );
    step(
        &wa,
        json!({"kind": "gap", "from": "2026-12-01T09:00:00Z",
        "to": "2026-12-01T10:00:00Z"}),
    );
    crate::programs::eventually("the gap", || {
        let status = ran(&d, &["status"], None).json();
        status["accounts"][1]["gaps"]
            .as_array()
            .is_some_and(|g| !g.is_empty())
    });
    assert_eq!(ran(&d, &["ack-gap", "wa-me", "1"], None).code, 0);

    // The person's reads, and a reload refused for a value that is an address.
    for args in [
        &["status"][..],
        &["attention"],
        &["config", "show"],
        &["config", "sources"],
    ] {
        assert_eq!(ran(&d, args, None).code, 0, "{args:?}");
    }
    let bad = WA_ME.replace("[\"rhei\"]", "[\"orders@supplier.example.org\"]");
    let mail_me = std::fs::read_to_string(d.config_dir().join("mail-me.toml")).unwrap();
    d.write_config(MAIN, &[("mail-me", &mail_me), ("wa-me", &bad)])
        .unwrap();
    let refused = ran(&d, &["reload"], None);
    assert_ne!(refused.code, 0, "{refused:?}");
    d.stop().unwrap();
    let log = d.log();
    assert!(
        log.contains("method=reply"),
        "the session was logged:\n{log}"
    );
    log
}

#[test]
fn a_representative_session_leaves_no_content_in_the_log() {
    // §FS-privacy.2.3: a line names accounts, keys, numbers, counts, durations, outcomes.
    let log = session(&[]);
    fixture().assert_absent(&log);
}

/// The lines of `log` written below info, at debug or trace. Akoe writes
/// none of its own there, so each one is a library's.
fn below_info(log: &str) -> Vec<&str> {
    log.lines()
        .filter(|line| matches!(line.split_whitespace().nth(1), Some("DEBUG" | "TRACE")))
        .collect()
}

#[test]
fn the_log_holds_no_content_at_its_most_verbose_level() {
    // §FS-privacy.2.3.2: whatever the level, and no library's own line at any.
    let log = session(&[("AKOE_LOG", "trace")]);
    fixture().assert_absent(&log);
    let library = below_info(&log);
    assert!(
        library.is_empty(),
        "a library's lines:\n{}",
        library.join("\n")
    );
}
