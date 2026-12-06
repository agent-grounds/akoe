//! `akoed`'s stop: every actor drops a read of the network it is in rather
//! than wait behind it, and records each outcome it holds, so recovery never
//! settles a known acceptance `unknown`; a `reload` or a pairing that reaches
//! its turn once the stop has begun changes nothing, so no store is opened
//! again under its live actor, and says so (§AR-ledger.3.1,
//! §AR-overview.5.1).

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use akoe_rpc::request::{BackupRequest, MessagesRequest, ReloadRequest};
use akoe_rpc::{ClientError, ErrorCode, Socket};
use akoe_testkit::ImapConfig;
use akoe_testkit::smtp::{Reaction, SmtpFault, Step};
use serde_json::json;

use super::joins::{held_acceptance, request};
use super::{akoe_operation, command, daemon, eventually, records};

fn messages() -> MessagesRequest {
    MessagesRequest {
        account: "mail-me".parse().unwrap(),
        scope: "all".parse().unwrap(),
    }
}

/// The log of the first run, up to its `stopped` line.
fn first_run(d: &akoe_testkit::Akoed) -> String {
    let log = d.log();
    let run: Vec<&str> = log
        .lines()
        .take_while(|l| !l.trim_end().ends_with("INFO stopped"))
        .collect();
    run.join("\n")
}

#[test]
fn an_outcome_held_is_recorded_at_akoed_s_stop_while_a_read_holds_the_account() {
    // §AR-ledger.3.1: the stop drops the read the actor is in, rather than queue the
    // record behind it, so the acceptance is recorded and the read holds no stop.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    held_acceptance(&d, &fake, "lead-15");
    command(&fake, json!({"do": "hang-read"}));
    let read = {
        let c = d.client();
        std::thread::spawn(move || c.call(messages()))
    };
    eventually("the read", || records(&fake, "read").len() == 1);
    let began = Instant::now();
    d.stop().unwrap();
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "the read held the stop for {:?}",
        began.elapsed()
    );
    assert!(read.join().unwrap().is_err(), "akoed stopped during it");
    d.start().unwrap();
    let (code, view) = akoe_operation(&d, &["--key", "lead-15"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn a_reload_queued_across_akoed_s_stop_opens_no_store_under_its_live_actor() {
    // §AR-overview.5.1: a reload that waited behind a backup, itself behind a read, reaches
    // its turn once the stop took the accounts out; it changes nothing, so no recovery
    // settles the attempt in flight, which ends in the stop's grace and is recorded.
    let (mut d, fake) = daemon();
    d.start().unwrap();
    command(&fake, json!({"do": "hang"}));
    let attempt = {
        let c = d.client();
        std::thread::spawn(move || c.call(request("lead-20")))
    };
    eventually("the submission", || fake.submissions().unwrap() == 1);
    command(&fake, json!({"do": "hang-read"}));
    let read = {
        let c = d.client();
        std::thread::spawn(move || c.call(messages()))
    };
    eventually("the read", || records(&fake, "read").len() == 1);
    let directory = d.home().join("copies");
    let backup = {
        let c = d.client();
        std::thread::spawn(move || c.call(BackupRequest { directory }))
    };
    std::thread::sleep(Duration::from_millis(300));
    let reload = {
        let c = d.client();
        std::thread::spawn(move || c.call(ReloadRequest {}))
    };
    std::thread::sleep(Duration::from_millis(300));
    let pid = d.pid().unwrap().to_string();
    let term = std::process::Command::new("kill")
        .args(["-TERM", &pid])
        .status();
    assert!(term.unwrap().success());
    match reload.join().unwrap() {
        Err(ClientError::Rpc(e)) => {
            assert_eq!(e.code, ErrorCode::Unavailable, "{}", e.message);
            assert!(e.message.contains("akoed is stopping"), "{}", e.message);
        }
        other => panic!("the reload changes nothing once the stop began: {other:?}"),
    }
    command(&fake, json!({"do": "release", "outcome": "accepted"}));
    let _ = attempt.join().unwrap();
    let _ = (read.join().unwrap(), backup.join().unwrap());
    d.wait_exit(Duration::from_secs(15)).unwrap();
    let run = first_run(&d);
    assert!(!run.contains("reloaded"), "{run}");
    assert!(!run.contains("recovered"), "{run}");
    d.start().unwrap();
    let (code, view) = akoe_operation(&d, &["--key", "lead-20"]);
    assert_eq!((code, &view["state"]), (0, &json!("accepted")), "{view}");
    assert_eq!(fake.submissions().unwrap(), 1);
}

#[test]
fn a_pairing_confirmed_once_akoed_s_stop_began_is_told_akoed_is_stopping() {
    // §AR-overview.5.1: a pairing that reaches its turn after the stop took the accounts
    // out writes nothing, and is answered `akoed is stopping`, not that the account is
    // restarting; a hung submission keeps mail-me's actor, and so akoed, alive meanwhile.
    let mut w = super::mail::world(ImapConfig::default());
    w.peers
        .smtp
        .fault(SmtpFault::new(Step::Message, Reaction::Hang));
    w.d.start().unwrap();
    let file = w.d.config_dir().join("mail-me.toml");
    let before = std::fs::read_to_string(&file).unwrap();
    let attempt = {
        let c = w.d.client();
        std::thread::spawn(move || c.call(request("lead-30")))
    };
    eventually("the submission", || w.peers.smtp.submissions().len() == 1);
    let mut pair = Command::new(&w.d.binaries().akoe)
        .args(["pair", "mail-me"])
        .env(akoe_testkit::akoed::HOME_ENV, w.d.home())
        .env(akoe_rpc::AKOE_SOCKET_DIR, w.d.socket_dir().dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut typed = pair.stdin.take().unwrap();
    // The password and the four choices; the confirmation waits for the stop.
    typed.write_all(b"app-password\n\n\n\n\n").unwrap();
    eventually("the login's folder list", || {
        w.peers.imap.log().count("LIST") == 1
    });
    std::thread::sleep(Duration::from_millis(300));
    let pid = w.d.pid().unwrap().to_string();
    let term = Command::new("kill").args(["-TERM", &pid]).status();
    assert!(term.unwrap().success());
    eventually("the sockets closed", || {
        !w.d.socket_dir().path(Socket::Admin).exists()
    });
    std::thread::sleep(Duration::from_millis(100));
    typed.write_all(b"y\n").unwrap();
    drop(typed);
    let out = pair.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(4), "{err}");
    assert!(err.contains("akoed is stopping; nothing changed"), "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    let _ = attempt.join().unwrap();
    w.d.wait_exit(Duration::from_secs(15)).unwrap();
}
