//! The scripted peers speak verified TLS, log every command, answer as a
//! server does and fire their faults where scripted (§AR-testing.3).

use std::sync::Arc;
use std::time::Duration;

use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::smtp::{Reaction, SmtpFault, Step};
use akoe_testkit::{ImapConfig, ImapPeer, Mail, SmtpConfig, SmtpPeer, TestCa};
use rustls::RootCertStore;
use rustls_pki_types::{CertificateDer, ServerName};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

type Line = BufReader<TlsStream<TcpStream>>;

async fn connect(ca: &TestCa, port: u16) -> Line {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(ca.root_der())).unwrap();
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let name = ServerName::try_from("127.0.0.1").unwrap();
    let tls = TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .unwrap();
    BufReader::new(tls)
}

async fn line(c: &mut Line) -> String {
    let mut s = String::new();
    tokio::time::timeout(Duration::from_secs(5), c.read_line(&mut s))
        .await
        .expect("the peer answers")
        .unwrap();
    s
}

/// Sends a tagged command and reads up to its tagged reply.
async fn command(c: &mut Line, tag: &str, cmd: &str) -> Vec<String> {
    c.get_mut()
        .write_all(format!("{tag} {cmd}\r\n").as_bytes())
        .await
        .unwrap();
    let mut out = Vec::new();
    loop {
        let l = line(c).await;
        let done = l.starts_with(&format!("{tag} "));
        out.push(l);
        if done {
            return out;
        }
    }
}

#[tokio::test]
async fn the_imap_peer_reads_without_marking_and_logs_each_command() {
    let ca = TestCa::new();
    let peer = ImapPeer::start(&ca, ImapConfig::default()).await;
    peer.create("INBOX", 7);
    let raw = Mail::new()
        .id("<a1@supplier.example.org>")
        .from("Ana <ana@example.org>")
        .to("owner@example.org")
        .subject("Order 12")
        .text("Hello")
        .build();
    let uid = peer.deliver("INBOX", raw, "2026-11-05T09:14:03Z");
    let mut c = connect(&ca, peer.port()).await;
    assert!(line(&mut c).await.starts_with("* OK"));
    let login = command(&mut c, "a1", "LOGIN \"owner@example.org\" \"app-password\"").await;
    assert!(login.last().unwrap().starts_with("a1 OK"));
    let ex = command(&mut c, "a2", "EXAMINE \"INBOX\"").await;
    assert!(ex.iter().any(|l| l.contains("[UIDVALIDITY 7]")));
    assert!(ex.last().unwrap().contains("[READ-ONLY]"));
    let search = command(&mut c, "a3", "UID SEARCH SINCE 1-Nov-2026").await;
    assert_eq!(search[0].trim_end(), format!("* SEARCH {uid}"));
    let fetch = command(&mut c, "a4", &format!("UID FETCH {uid} (UID BODY[])")).await;
    assert!(fetch[0].contains("BODY[] {"));
    // EXAMINE is read-only: a fetch without PEEK sets no flag, and STORE is refused.
    assert!(peer.folder("INBOX").unwrap().messages[0].flags.is_empty());
    let store = command(&mut c, "a5", &format!("UID STORE {uid} +FLAGS (\\Seen)")).await;
    assert!(store.last().unwrap().starts_with("a5 NO"));
    let log = peer.log();
    assert_eq!(log.lines()[0], "LOGIN ***");
    assert_eq!(log.count("UID FETCH"), 1);
    assert_eq!(log.connections(), vec![1]);
}

#[tokio::test]
async fn an_imap_fault_fires_once_at_its_command() {
    let ca = TestCa::new();
    let peer = ImapPeer::start(&ca, ImapConfig::default()).await;
    peer.create("INBOX", 1);
    peer.create("Sent", 1);
    peer.fault(Fault::new("EXAMINE \"Sent\"", Action::Drop));
    let mut c = connect(&ca, peer.port()).await;
    line(&mut c).await;
    command(&mut c, "a1", "LOGIN \"owner@example.org\" \"app-password\"").await;
    command(&mut c, "a2", "EXAMINE \"INBOX\"").await;
    c.get_mut()
        .write_all(b"a3 EXAMINE \"Sent\"\r\n")
        .await
        .unwrap();
    let mut rest = String::new();
    let n = c.read_line(&mut rest).await.unwrap_or(0);
    assert_eq!(n, 0, "the connection was dropped, not answered");
    let mut c = connect(&ca, peer.port()).await;
    line(&mut c).await;
    command(&mut c, "b1", "LOGIN \"owner@example.org\" \"app-password\"").await;
    let again = command(&mut c, "b2", "EXAMINE \"Sent\"").await;
    assert!(again.last().unwrap().starts_with("b2 OK"));
}

#[tokio::test]
async fn the_smtp_peer_records_a_message_reset_after_its_final_dot() {
    let ca = TestCa::new();
    let peer = SmtpPeer::start(&ca, SmtpConfig::default()).await;
    peer.fault(SmtpFault::new(Step::Message, Reaction::Drop));
    let mut c = connect(&ca, peer.port()).await;
    assert!(line(&mut c).await.starts_with("220"));
    let mut send = async |cmd: &str| {
        c.get_mut()
            .write_all(format!("{cmd}\r\n").as_bytes())
            .await
            .unwrap();
        let mut last;
        loop {
            last = line(&mut c).await;
            if last.len() < 4 || last.as_bytes()[3] != b'-' {
                return last;
            }
        }
    };
    assert!(send("EHLO client.example.org").await.starts_with("250"));
    // "\0owner@example.org\0app-password" in base64.
    let plain = "AG93bmVyQGV4YW1wbGUub3JnAGFwcC1wYXNzd29yZA==";
    assert!(
        send(&format!("AUTH PLAIN {plain}"))
            .await
            .starts_with("235")
    );
    assert!(
        send("MAIL FROM:<owner@example.org>")
            .await
            .starts_with("250")
    );
    assert!(send("RCPT TO:<ana@example.org>").await.starts_with("250"));
    assert!(send("DATA").await.starts_with("354"));
    c.get_mut()
        .write_all(b"Subject: Hi\r\n\r\n..dot\r\n.\r\n")
        .await
        .unwrap();
    let mut rest = String::new();
    assert_eq!(c.read_line(&mut rest).await.unwrap_or(0), 0);
    let subs = peer.submissions();
    assert_eq!(subs.len(), 1);
    assert!(!subs[0].accepted);
    assert_eq!(subs[0].rcpt_to, vec!["ana@example.org"]);
    assert!(subs[0].data.ends_with(b"\r\n.dot\r\n"));
    assert_eq!(peer.log().count("AUTH PLAIN ***"), 1);
}

#[tokio::test]
async fn the_smtp_peer_answers_a_delayed_final_dot_late_and_accepts_it() {
    let ca = TestCa::new();
    let peer = SmtpPeer::start(&ca, SmtpConfig::default()).await;
    let late = Duration::from_millis(400);
    peer.fault(SmtpFault::new(Step::Message, Reaction::Delay(late)));
    let mut c = connect(&ca, peer.port()).await;
    assert!(line(&mut c).await.starts_with("220"));
    let mut send = async |cmd: &str| {
        c.get_mut()
            .write_all(format!("{cmd}\r\n").as_bytes())
            .await
            .unwrap();
        let mut last;
        loop {
            last = line(&mut c).await;
            if last.len() < 4 || last.as_bytes()[3] != b'-' {
                return last;
            }
        }
    };
    assert!(send("EHLO client.example.org").await.starts_with("250"));
    let plain = "AG93bmVyQGV4YW1wbGUub3JnAGFwcC1wYXNzd29yZA==";
    assert!(
        send(&format!("AUTH PLAIN {plain}"))
            .await
            .starts_with("235")
    );
    assert!(
        send("MAIL FROM:<owner@example.org>")
            .await
            .starts_with("250")
    );
    assert!(send("RCPT TO:<ana@example.org>").await.starts_with("250"));
    assert!(send("DATA").await.starts_with("354"));
    let began = std::time::Instant::now();
    assert!(
        send("Subject: Hi\r\n\r\nslow\r\n.")
            .await
            .starts_with("250")
    );
    assert!(
        began.elapsed() >= late,
        "answered after {:?}",
        began.elapsed()
    );
    let subs = peer.submissions();
    assert_eq!(subs.len(), 1);
    assert!(subs[0].accepted, "a late 250 still accepts the message");
    assert_eq!(peer.log().count("DATA"), 1);
}
