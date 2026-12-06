//! The harness's own test of how it waits for a GreenMail container's users
//! (§AR-testing.9.2.1), against a server on the loopback address, so it runs
//! on every push. It is kept out of [`crate::plain`], which the end-to-end
//! suite's loop on GreenMail shares, so it runs once.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use crate::greenmail::USERS;
use crate::plain::ready;

/// A plain IMAP server on the loopback address that greets at once,
/// answers the first `refused` logins `NO`, as GreenMail does before it
/// has created its users, and every later one `OK`: its port, and the
/// thread that answers how many logins it saw by its `sessions`th
/// `LOGOUT`.
fn greets_before_its_users(
    refused: usize,
    sessions: usize,
) -> (u16, std::thread::JoinHandle<usize>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut logins, mut logouts) = (0, 0);
        for tcp in listener.incoming() {
            let mut write = tcp.unwrap();
            let mut read = BufReader::new(write.try_clone().unwrap());
            write
                .write_all(b"* OK IMAP4rev1 Server GreenMail ready\r\n")
                .unwrap();
            let mut line = String::new();
            while read.read_line(&mut line).is_ok_and(|n| n > 0) {
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                let reply = if command.starts_with("LOGIN ") {
                    logins += 1;
                    if logins <= refused {
                        "NO LOGIN failed. Invalid login/password"
                    } else {
                        "OK LOGIN completed"
                    }
                } else if command == "LOGOUT" {
                    "OK LOGOUT completed"
                } else {
                    "BAD unexpected"
                };
                write
                    .write_all(format!("{tag} {reply}\r\n").as_bytes())
                    .unwrap();
                if command == "LOGOUT" {
                    logouts += 1;
                    if logouts == sessions {
                        return logins;
                    }
                    break;
                }
                line.clear();
            }
        }
        logins
    });
    (port, server)
}

#[test]
fn readiness_waits_for_the_users_not_the_greeting() {
    // §AR-testing.9.2.1: a login refused after the greeting is not ready yet.
    let (port, server) = greets_before_its_users(2, USERS.len());
    ready(port, &USERS);
    assert_eq!(
        server.join().unwrap(),
        4,
        "the owner refused twice, then both in"
    );
}
