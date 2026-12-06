//! The send path of a real mail account, `akoe-net-mail`, against the test
//! kit's IMAP and SMTP servers: a reply whose newest headers the index lacks
//! reads them with `BODY.PEEK` and is submitted once; the Sent filing searches
//! before it appends again; a stale refusal's words are read with `BODY.PEEK`;
//! settle moves the thread by `UID MOVE` (§AR-networks.4, §AR-ledger.3,
//! §AR-store.4, §AR-overview.4.3, §AR-testing.3).

use std::time::Duration;

use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{Akoed, ImapConfig, Mail, Served, SmtpConfig};
use serde_json::json;

use super::{MAIN, SUPPLIER, eventually, forge_reply, forge_request, observe, thread};

/// `mail-me` on the peers: a real adapter, trusting the test CA.
pub(super) struct World {
    pub(super) d: Akoed,
    pub(super) peers: Served,
}

pub(super) fn world(imap: ImapConfig) -> World {
    let gmail = if imap.gmail { "gmail = true\n" } else { "" };
    let peers = Served::start(imap, SmtpConfig::default());
    for (folder, validity) in [("INBOX", 7), ("Archive", 8), ("Sent", 9)] {
        peers.imap.create(folder, validity);
    }
    let d = Akoed::new().expect("the test binaries are built");
    let ca = d.home().join("ca.pem");
    std::fs::write(&ca, peers.ca.root_pem()).unwrap();
    let account = format!(
        r#"network = "mail"
senders = ["crop-warden"]

[mail]
address = "owner@example.org"
{}imap = {{ host = "127.0.0.1", port = {}, tls = "implicit" }}
smtp = {{ host = "127.0.0.1", port = {}, tls = "implicit" }}
ca_file = "{}"

[[scope]]
provider = "mail-me"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
"#,
        gmail,
        peers.imap.port(),
        peers.smtp.port(),
        ca.display()
    );
    d.write_config(MAIN, &[("mail-me", &account)]).unwrap();
    let secrets = d.secrets_dir("mail-me");
    std::fs::create_dir_all(&secrets).unwrap();
    std::fs::write(secrets.join("secret"), "app-password\n").unwrap();
    World { d, peers }
}

/// The supplier's message `id`, saying `text`.
fn supplier(id: &str, text: &str) -> Vec<u8> {
    Mail::new()
        .id(id)
        .from(SUPPLIER)
        .to("owner@example.org")
        .cc("bo@example.com")
        .subject("Seed potatoes")
        .date("Tue, 01 Dec 2026 09:00:00 +0000")
        .text(text)
        .build()
}

fn folder_len(w: &World, name: &str) -> usize {
    w.peers.imap.folder(name).map_or(0, |f| f.messages.len())
}

#[test]
fn a_reply_reads_unindexed_headers_is_submitted_once_and_filed_in_sent() {
    let mut w = world(ImapConfig::default());
    let raw = supplier("<o1@supplier.example.org>", "How many crates?");
    w.peers.imap.deliver("INBOX", raw, "2026-12-01T09:00:00Z");
    let t = thread(&w.d, &["<o1@supplier.example.org>"], false);
    w.d.start().unwrap();
    let text = "Ten crates, please.";
    assert_eq!(
        forge_reply(&w.d, t.target(), text),
        (0, json!({"status": "accepted"}))
    );
    let sent = w.peers.smtp.submissions();
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].rcpt_to.iter().any(|r| r.contains(SUPPLIER)),
        "{sent:?}"
    );
    let data = String::from_utf8_lossy(&sent[0].data);
    assert!(
        data.contains("In-Reply-To: <o1@supplier.example.org>"),
        "{data}"
    );
    assert!(data.contains("Subject: Re: Seed potatoes"), "{data}");
    eventually("the Sent copy", || folder_len(&w, "Sent") == 1);
    let log = w.peers.imap.log();
    assert_eq!(log.count("SELECT"), 0, "{:?}", log.lines());
    assert_eq!(log.count("STORE"), 0, "{:?}", log.lines());
    assert_eq!(log.count("APPEND"), 1);
    assert_eq!(folder_len(&w, "INBOX"), 1);
    // The replay opens no session.
    assert_eq!(
        forge_reply(&w.d, t.target(), text),
        (0, json!({"status": "accepted"}))
    );
    assert_eq!(w.peers.smtp.submissions().len(), 1);
    w.d.stop().unwrap();
    super::log_is_clean(&w.d, &[text, "How many crates"]);
}

#[test]
fn a_sent_filing_whose_append_was_cut_is_searched_for_and_not_filed_twice() {
    let mut w = world(ImapConfig::default());
    w.peers
        .imap
        .fault(Fault::new("APPEND", Action::ApplyThenDrop));
    w.d.start_with(&[("AKOE_FOLLOW_UP_EVERY_MS", "100")])
        .unwrap();
    let (code, out) = super::akoe_send(&w.d, "lead-30", "ana@example.com", "Eight sacks.");
    assert_eq!(code, 0, "{out}");
    eventually("the search that finds the copy", || {
        w.peers.imap.log().count("UID SEARCH HEADER Message-ID") >= 2
    });
    std::thread::sleep(Duration::from_millis(400));
    let log = w.peers.imap.log();
    assert_eq!(log.count("APPEND"), 1, "{:?}", log.lines());
    assert_eq!(folder_len(&w, "Sent"), 1);
    assert_eq!(
        log.count("UID SEARCH HEADER Message-ID"),
        2,
        "done once found, so not searched again"
    );
    assert_eq!(w.peers.smtp.submissions().len(), 1, "never submitted again");
}

#[test]
fn a_stale_reply_names_the_newer_messages_words_read_with_body_peek() {
    // §AR-store.4: mail words are never stored; the refusal reads them.
    let mut w = world(ImapConfig::default());
    for (n, (id, text)) in [
        ("<o1@supplier.example.org>", "€100 a crate."),
        ("<o2@supplier.example.org>", "€1,000"),
    ]
    .into_iter()
    .enumerate()
    {
        let at = format!("2026-12-01T09:0{n}:00Z");
        w.peers.imap.deliver("INBOX", supplier(id, text), &at);
    }
    let t = thread(&w.d, &["<o1@supplier.example.org>"], true);
    let mut store = akoe_store::Store::open(&w.d.store_path("mail-me")).unwrap();
    observe(&mut store, t.key, "<o2@supplier.example.org>", 1, true);
    drop(store);
    w.d.start().unwrap();
    assert_eq!(
        forge_reply(&w.d, t.target(), "Ten crates at €100."),
        (
            0,
            json!({"status": "refused", "note": "mail-me: stale: newer message from \
            orders@supplier.example.org: \"€1,000\"; nothing sent"})
        )
    );
    let log = w.peers.imap.log();
    assert_eq!(log.count("UID FETCH"), 1, "{:?}", log.lines());
    assert!(log.starting("UID FETCH")[0].contains("BODY.PEEK[]"));
    assert_eq!((log.count("SELECT"), log.count("STORE")), (0, 0));
    assert!(w.peers.smtp.submissions().is_empty());
    w.d.stop().unwrap();
    super::log_is_clean(&w.d, &["€1,000", "€100"]);
}

#[test]
fn settle_moves_the_thread_by_uid_move_and_asked_again_is_done() {
    let mut w = world(ImapConfig::default());
    for (n, id) in ["<o1@supplier.example.org>", "<o2@supplier.example.org>"]
        .into_iter()
        .enumerate()
    {
        let at = format!("2026-12-01T09:0{n}:00Z");
        w.peers.imap.deliver("INBOX", supplier(id, "Crates?"), &at);
    }
    let t = thread(
        &w.d,
        &["<o1@supplier.example.org>", "<o2@supplier.example.org>"],
        true,
    );
    w.d.start().unwrap();
    let settle = |w: &World| {
        let request = forge_request(json!(t.id.as_str()), None);
        let out = w.d.forge(&["settle"], &request).unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        )
    };
    assert_eq!(settle(&w), (Some(0), "{}".to_owned()));
    assert_eq!((folder_len(&w, "INBOX"), folder_len(&w, "Archive")), (0, 2));
    assert_eq!(w.peers.imap.log().count("UID MOVE"), 1);
    assert_eq!(settle(&w), (Some(0), "{}".to_owned()));
    // The index still names the moved UIDs, which UIDVALIDITY never reuses.
    assert_eq!((folder_len(&w, "INBOX"), folder_len(&w, "Archive")), (0, 2));
    assert!(w.peers.smtp.submissions().is_empty());
}

#[test]
fn settle_on_a_server_without_move_is_refused_and_nothing_moves() {
    let mut w = world(ImapConfig {
        offers_move: false,
        ..ImapConfig::default()
    });
    let raw = supplier("<o1@supplier.example.org>", "Crates?");
    w.peers.imap.deliver("INBOX", raw, "2026-12-01T09:00:00Z");
    let t = thread(&w.d, &["<o1@supplier.example.org>"], true);
    w.d.start().unwrap();
    let request = forge_request(json!(t.id.as_str()), None);
    let out = w.d.forge(&["settle"], &request).unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        "mail-me: refused: settle: this IMAP server does not offer MOVE"
    );
    assert_eq!(folder_len(&w, "INBOX"), 1);
}

#[test]
fn a_gmail_label_is_a_follow_up_repeated_until_the_copy_is_there() {
    // §AR-ledger.3's example: the label waits; no second SMTP session opens.
    let mut w = world(ImapConfig {
        gmail: true,
        ..ImapConfig::default()
    });
    w.d.start_with(&[("AKOE_FOLLOW_UP_EVERY_MS", "100")])
        .unwrap();
    let body = w.d.home().join("body.txt");
    std::fs::write(&body, "Nine sacks.").unwrap();
    let out =
        w.d.akoe(
            &[
                "send",
                "--account",
                "mail-me",
                "--as",
                "crop-warden",
                "--key",
                "lead-40",
                "--to",
                "cy@example.com",
                "--label",
                "suppliers",
                "--body-file",
                body.to_str().unwrap(),
            ],
            None,
        )
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    eventually("a label pass that finds no copy", || {
        w.peers.imap.log().count("UID SEARCH HEADER Message-ID") >= 1
    });
    assert_eq!(w.peers.imap.log().count("UID STORE"), 0);
    // Gmail files the submitted copy itself, later.
    let id = super::akoe_operation(&w.d, &["1"]).1["native_id"].clone();
    let copy = Mail::new()
        .id(id.as_str().unwrap())
        .from("owner@example.org")
        .to("cy@example.com")
        .subject("Seed potatoes")
        .text("Nine sacks.")
        .build();
    w.peers.imap.deliver("Sent", copy, "2026-12-01T10:00:00Z");
    eventually("the label", || w.peers.imap.log().count("UID STORE") == 1);
    std::thread::sleep(Duration::from_millis(400));
    let log = w.peers.imap.log();
    let stored = log.starting("UID STORE");
    assert_eq!(stored.len(), 1, "{:?}", log.lines());
    assert!(
        stored[0].contains("+X-GM-LABELS (\"suppliers\")"),
        "{stored:?}"
    );
    assert_eq!(log.count("APPEND"), 0, "Gmail files Sent itself");
    assert_eq!(w.peers.smtp.submissions().len(), 1);
    let settle =
        w.d.forge(&["settle"], &forge_request(json!("k1"), None))
            .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&settle.stderr).trim(),
        "mail-me: refused: settle: settle on Gmail waits for a Gmail test account to prove \
         the move"
    );
}
