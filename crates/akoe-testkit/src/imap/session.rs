//! One connection to the scripted IMAP peer: the greeting, literals, the
//! command log and the faults, around each command (§AR-testing.3).

use std::sync::Arc;

use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

use super::commands::{After, Session};
use super::{Action, Shared};
use crate::conn::Conn;
use crate::proto::{self, Arg};

/// Serves one accepted socket until the client leaves or a fault ends it.
pub(crate) async fn serve(mut tcp: TcpStream, shared: Arc<Shared>) {
    let (id, connect_fault) = shared.open_connection();
    match connect_fault {
        Some(Action::Drop) => return,
        Some(Action::Hang) => {
            let mut sink = [0u8; 1024];
            while matches!(tcp.read(&mut sink).await, Ok(n) if n > 0) {}
            return;
        }
        _ => {}
    }
    let security = shared.config.security;
    let Ok(mut conn) = Conn::accept(tcp, shared.acceptor.clone(), security).await else {
        return;
    };
    if conn
        .write(b"* OK akoe-testkit IMAP ready\r\n")
        .await
        .is_err()
    {
        return;
    }
    let mut session = Session::new(Arc::clone(&shared));
    loop {
        let Some(command) = read_command(&mut conn).await else {
            return;
        };
        let (args, line) = match command {
            Ok(c) => c,
            Err(()) => {
                if conn.write(b"* BAD unparsable command\r\n").await.is_err() {
                    return;
                }
                continue;
            }
        };
        let tag = args
            .first()
            .and_then(Arg::text)
            .unwrap_or_else(|| "*".to_owned());
        shared.log(id, line.clone());
        let action = shared.fault_for(&line);
        let refusal = match &action {
            Some(Action::Drop) => return,
            Some(Action::Hang) => {
                conn.hang().await;
                return;
            }
            Some(Action::No(t)) => Some(format!("{tag} NO {t}\r\n")),
            Some(Action::Bad(t)) => Some(format!("{tag} BAD {t}\r\n")),
            _ => None,
        };
        if let Some(r) = refusal {
            if conn.write(r.as_bytes()).await.is_err() {
                return;
            }
            continue;
        }
        if let Some(Action::Expunge { folder, uid }) = &action {
            if let Some(f) = shared.state().folder_mut(folder) {
                f.messages.retain(|m| m.uid != *uid);
            }
        }
        let reply = session
            .execute(&tag, args.get(1..).unwrap_or(&[]), &mut conn)
            .await;
        match action {
            Some(Action::ApplyThenDrop) => return,
            Some(Action::ApplyThenHang) => {
                conn.hang().await;
                return;
            }
            Some(Action::Unsolicited(line)) => {
                if conn.write(format!("{line}\r\n").as_bytes()).await.is_err() {
                    return;
                }
            }
            _ => {}
        }
        if conn.write(&reply.bytes).await.is_err() {
            return;
        }
        match reply.after {
            After::Close => return,
            After::StartTls => {
                if conn.start_tls().await.is_err() {
                    return;
                }
            }
            After::Nothing => {}
        }
    }
}

type Command = Result<(Vec<Arg>, String), ()>;

/// Reads one command, its literals spliced in, and the line the log keeps:
/// the first line without its tag, with a `LOGIN` password masked.
async fn read_command(conn: &mut Conn) -> Option<Command> {
    let first = conn.read_line().await.ok()??;
    let text = String::from_utf8_lossy(&first).into_owned();
    let mut line = text
        .split_once(' ')
        .map_or(String::new(), |(_, rest)| rest.to_owned());
    if line.len() >= 6 && line[..6].eq_ignore_ascii_case("LOGIN ") {
        line = "LOGIN ***".to_owned();
    }
    let mut args = Vec::new();
    let mut cur = first;
    loop {
        match proto::literal_at_end(&cur) {
            Some((n, before)) => {
                let Ok(parsed) = proto::parse(before) else {
                    return Some(Err(()));
                };
                args.extend(parsed);
                conn.write(b"+ Ready for literal data\r\n").await.ok()?;
                args.push(Arg::Str(conn.read_exact(n).await.ok()?));
                cur = conn.read_line().await.ok()??;
            }
            None => {
                let Ok(parsed) = proto::parse(&cur) else {
                    return Some(Err(()));
                };
                args.extend(parsed);
                return Some(Ok((args, line)));
            }
        }
    }
}
