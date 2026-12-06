//! The three sockets: one JSON request per connection, its answer, and close
//! (§AR-rpc.1, §AR-overview.2).
//!
//! Each connection's peer credentials (`SO_PEERCRED`) are read before its
//! request, and the caller's uid travels with the request as evidence for the
//! ledger, never as authorization: the socket's permissions authorize
//! (§AR-overview.2). A method that arrives on a socket that does not answer it
//! is answered `wrong-socket`, so the socket, not the method's name, grants
//! (§AR-rpc.1). A request runs to its end in `akoed` whether or not its client
//! is still there: an attempt belongs to `akoed`, not to the client
//! (§AR-overview.4.2).

mod bind;
mod conn;

pub use bind::{BindError, Listeners, bind_all};
pub use conn::{Conn, PairIo};

use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;

use akoe_rpc::frame::{self, Answer};
use akoe_rpc::views::Done;
use akoe_rpc::{RpcError, Socket};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinSet;

use crate::daemon::Daemon;
use crate::log::Line;
use crate::{actor, dispatch};

/// How long shutdown waits for the actors to finish what they hold.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// Who is on the other end of a connection, from `SO_PEERCRED`
/// (§AR-overview.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peer {
    /// The caller's uid, which every admitted operation records.
    pub uid: u32,
    /// The caller's gid.
    pub gid: u32,
    /// The caller's pid, where the kernel gives it.
    pub pid: Option<i32>,
}

/// What one request carries beside itself: the daemon, its caller and the
/// socket it came in on.
#[derive(Clone)]
pub struct Ctx {
    /// The daemon's shared state.
    pub daemon: Daemon,
    /// The caller.
    pub peer: Peer,
    /// The socket the request came in on.
    pub socket: Socket,
}

/// Serves the sockets until `shutdown` resolves, then removes them and stops
/// every actor at once, each recording any outcome it holds unrecorded.
pub async fn serve(daemon: Daemon, listeners: Listeners, shutdown: impl Future<Output = ()>) {
    let mut accepting = JoinSet::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    for (socket, listener, path) in listeners.sockets {
        paths.push(path);
        accepting.spawn(accept(daemon.clone(), socket, listener));
    }
    shutdown.await;
    accepting.abort_all();
    bind::remove_all(&paths);
    // Each actor drops the visit it is in and records what it holds at once; an attempt
    // in flight off the actor may hold it past the grace (§AR-ledger.3.1).
    let mut stopping = JoinSet::new();
    for running in daemon.take_accounts() {
        stopping.spawn(tokio::time::timeout(STOP_GRACE, running.stop()));
    }
    while stopping.join_next().await.is_some() {}
    Line::new("stopped").info();
}

async fn accept(daemon: Daemon, socket: Socket, listener: UnixListener) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(connection(daemon.clone(), socket, stream));
            }
            Err(_) => {
                Line::new("accept failed")
                    .outcome(socket.file_name())
                    .warn();
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    }
}

async fn connection(daemon: Daemon, socket: Socket, stream: UnixStream) {
    let Ok(cred) = stream.peer_cred() else {
        Line::new("no peer credentials")
            .outcome(socket.file_name())
            .warn();
        return;
    };
    let peer = Peer {
        uid: cred.uid(),
        gid: cred.gid(),
        pid: cred.pid(),
    };
    let mut conn = Conn::new(stream);
    let line = match conn.request_line().await {
        Ok(Some(line)) => line,
        // A client that left before writing a request asked nothing, and a
        // read that failed or timed out leaves no one to answer; a line that
        // is too long or not UTF-8 is answered below (§AR-rpc.3.3).
        Ok(None) | Err(_) => return,
    };
    let ctx = Ctx {
        daemon,
        peer,
        socket,
    };
    let answer = match frame::decode_request_line(&line) {
        Err(e) => {
            Line::new("request").outcome("unreadable").warn();
            error_line(e)
        }
        Ok(request) if request.method().socket() != socket => {
            Line::new("request")
                .method(request.method())
                .outcome("wrong-socket")
                .info();
            error_line(RpcError::wrong_socket(request.method(), socket))
        }
        Ok(request) => {
            // So a test build's visit notes name the method (§AR-testing.5.1).
            let method = request.method();
            actor::serving(method, dispatch::dispatch(&ctx, request, &mut conn)).await
        }
    };
    // The client may be gone; what the request did stands all the same.
    let _ = conn.write_line(&answer).await;
}

/// An error answer line.
pub(crate) fn error_line(e: RpcError) -> String {
    frame::encode_answer::<Done>(&Answer::Error(e))
}
