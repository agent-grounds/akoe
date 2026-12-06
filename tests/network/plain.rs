//! The test's own clients of a server's plain ports, playing the owner's
//! other clients and the supplier: [`Plain`], a bare IMAP session, and
//! [`deliver`], one SMTP transaction. [`ready`] is how
//! [`crate::greenmail::GreenMail::start`] waits for a container's users
//! (§AR-testing.9.2.1).

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// Waits, for up to 60 seconds, until each of `users` logs in on the plain
/// IMAP `port`. GreenMail greets before it has created its users and refuses
/// a login in between with `NO`, so neither a greeting nor a refused login
/// is ready yet (§AR-testing.9.2.1).
pub fn ready(port: u16, users: &[(&str, &str)]) {
    let until = Instant::now() + Duration::from_secs(60);
    for (user, password) in users {
        loop {
            let mut s = Plain::connect(port, until);
            let (_, done) = s.exchange(&format!("LOGIN {user} {password}"));
            if done.starts_with("OK") {
                s.logout();
                break;
            }
            assert!(
                done.starts_with("NO") && Instant::now() < until,
                "GreenMail did not let {user} log in on {port}: {done}"
            );
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

/// A bare IMAP session on the plain port: another client of the owner's, or
/// the supplier's.
pub struct Plain {
    read: BufReader<TcpStream>,
    write: TcpStream,
    tag: u32,
}

impl Plain {
    /// Connects, retrying until the server greets, and logs in, which must
    /// succeed: [`crate::greenmail::GreenMail::start`] has waited for the
    /// users.
    pub fn login(port: u16, user: &str, password: &str) -> Self {
        let mut s = Self::connect(port, Instant::now() + Duration::from_secs(60));
        s.run(&format!("LOGIN {user} {password}"));
        s
    }

    /// Connects, retrying until the server greets or `until` passes.
    fn connect(port: u16, until: Instant) -> Self {
        loop {
            if let Ok(tcp) = TcpStream::connect(("127.0.0.1", port)) {
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let mut read = BufReader::new(tcp.try_clone().unwrap());
                let mut greeting = String::new();
                if read.read_line(&mut greeting).is_ok_and(|n| n > 0) {
                    return Self {
                        read,
                        write: tcp,
                        tag: 0,
                    };
                }
            }
            assert!(Instant::now() < until, "GreenMail did not greet on {port}");
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Runs `command` and answers every line up to its tagged `OK`.
    pub fn run(&mut self, command: &str) -> String {
        let (out, done) = self.exchange(command);
        assert!(done.starts_with("OK"), "{command}: {done}");
        out
    }

    /// Runs `command`: every line up to its tagged answer, and that answer
    /// after its tag.
    fn exchange(&mut self, command: &str) -> (String, String) {
        self.tag += 1;
        let tag = format!("t{}", self.tag);
        write!(self.write, "{tag} {command}\r\n").unwrap();
        let mut out = String::new();
        loop {
            let mut line = String::new();
            assert!(
                self.read.read_line(&mut line).unwrap() > 0,
                "{command}: closed"
            );
            out.push_str(&line);
            if let Some(rest) = line.strip_prefix(&format!("{tag} ")) {
                let done = rest.trim_end().to_owned();
                return (out, done);
            }
        }
    }

    /// How many messages `folder` holds.
    pub fn count(&mut self, folder: &str) -> usize {
        let out = self.run(&format!("STATUS {folder} (MESSAGES)"));
        let at = out.find("MESSAGES ").expect("a STATUS answer") + "MESSAGES ".len();
        out[at..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap()
    }

    /// Logs out.
    pub fn logout(mut self) {
        self.run("LOGOUT");
    }
}

/// Delivers `raw` from `from` to `to` through the plain SMTP port, as the
/// supplier's server would.
pub fn deliver(port: u16, from: &str, to: &str, raw: &str) {
    let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut read = BufReader::new(tcp.try_clone().unwrap());
    let mut write = tcp;
    let mut expect = |code: &str| loop {
        let mut line = String::new();
        read.read_line(&mut line).unwrap();
        assert!(line.starts_with(code), "expected {code}, got {line:?}");
        if line.as_bytes().get(3) != Some(&b'-') {
            break;
        }
    };
    expect("220");
    for (line, code) in [
        ("EHLO localhost".to_owned(), "250"),
        (format!("MAIL FROM:<{from}>"), "250"),
        (format!("RCPT TO:<{to}>"), "250"),
        ("DATA".to_owned(), "354"),
    ] {
        write!(write, "{line}\r\n").unwrap();
        expect(code);
    }
    let body = raw.replace("\r\n.", "\r\n..");
    write!(write, "{body}\r\n.\r\n").unwrap();
    expect("250");
    write!(write, "QUIT\r\n").unwrap();
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::ready;
    use crate::greenmail::USERS;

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
}
