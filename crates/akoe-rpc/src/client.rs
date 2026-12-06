//! The blocking client `akoe` and `akoe-forge` share (§AR-rpc, §AR-crates.1).
//!
//! It connects to the method's socket in a directory the caller names, writes
//! one request line and reads one answer line. A client that cannot connect
//! exits 69, as does one whose `akoed` closes before answering, since it
//! stopped running; one refused the admin socket by its permissions says to
//! run the command as `sudo -u akoe` (§AR-rpc.3).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use crate::answer_admin::{PairAnswer, PairProgress, PairReply};
use crate::error::RpcError;
use crate::exit;
use crate::frame::{self, Answer, ClientLine, MAX_LINE_BYTES, StreamLine};
use crate::request::{Call, PairRequest, Request};
use crate::socket::{Socket, SocketDir};

/// Why a call got no answer, or got an error (§AR-rpc.3).
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The socket is not there, or nothing listens on it: Akoe is not running.
    #[error("Akoe is not running, or cannot be reached at {path}: {source}")]
    Unreachable {
        /// The socket's path.
        path: PathBuf,
        /// What connecting said.
        source: io::Error,
    },
    /// The socket's permissions refused this user.
    #[error("{path} refused this user; run the command as sudo -u akoe")]
    Denied {
        /// The socket's path.
        path: PathBuf,
    },
    /// The connection failed after it was made.
    #[error("the connection to akoed failed: {0}")]
    Io(#[from] io::Error),
    /// The answer could not be read: a defect.
    #[error("akoed's answer cannot be read: {0}")]
    Malformed(String),
    /// `akoed` answered with an error.
    #[error("{0}")]
    Rpc(RpcError),
}

impl ClientError {
    /// `akoe`'s exit code for it (§AR-rpc.3).
    pub fn exit_code(&self) -> u8 {
        match self {
            ClientError::Unreachable { .. } | ClientError::Denied { .. } | ClientError::Io(_) => {
                exit::UNREACHABLE
            }
            ClientError::Malformed(_) => exit::INTERNAL,
            ClientError::Rpc(e) => e.code.akoe_exit().unwrap_or(exit::FORGE_FAILURE),
        }
    }
}

/// A blocking client over one socket directory.
#[derive(Debug, Clone)]
pub struct Client {
    dir: SocketDir,
    timeout: Option<Duration>,
}

impl Client {
    /// A client of the sockets in `dir`, with no read timeout.
    pub fn new(dir: SocketDir) -> Self {
        Self { dir, timeout: None }
    }

    /// A client of the directory `AKOE_SOCKET_DIR` names, or `/run/akoe`.
    pub fn from_env() -> Self {
        Self::new(SocketDir::from_env())
    }

    /// The same client, giving up on a read after `timeout`.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// The socket directory.
    pub fn dir(&self) -> &SocketDir {
        &self.dir
    }

    /// Calls `request`'s method on its own socket.
    pub fn call<C: Call>(&self, request: C) -> Result<C::Answer, ClientError> {
        self.call_on(C::socket(), request)
    }

    /// Calls `request`'s method on `socket`, which a test uses to see
    /// `wrong-socket`.
    pub fn call_on<C: Call>(&self, socket: Socket, request: C) -> Result<C::Answer, ClientError> {
        let (mut stream, mut reader) = self.connect(socket)?;
        stream.write_all(frame::encode_request(&request.into()).as_bytes())?;
        let line = read_line(&mut reader)?;
        let answer: Answer<C::Answer> =
            frame::decode_answer(&line).map_err(|e| ClientError::Malformed(e.to_string()))?;
        Result::from(answer).map_err(ClientError::Rpc)
    }

    /// Calls `pair`, handing each progress line to `on_progress`, whose reply,
    /// where it gives one, is written back (§AR-rpc.1).
    pub fn pair(
        &self,
        request: PairRequest,
        mut on_progress: impl FnMut(&PairProgress) -> Option<PairReply>,
    ) -> Result<PairAnswer, ClientError> {
        let (mut stream, mut reader) = self.connect(Socket::Admin)?;
        stream.write_all(frame::encode_request(&Request::Pair(request)).as_bytes())?;
        loop {
            let line = read_line(&mut reader)?;
            let parsed: StreamLine<PairProgress, PairAnswer> =
                serde_json::from_str(line.trim_end())
                    .map_err(|e| ClientError::Malformed(e.to_string()))?;
            match parsed {
                StreamLine::Progress(p) => {
                    if let Some(reply) = on_progress(&p) {
                        stream.write_all(frame::line(&ClientLine::Answer(reply)).as_bytes())?;
                    }
                }
                StreamLine::Ok(answer) => return Ok(answer),
                StreamLine::Error(e) => return Err(ClientError::Rpc(e)),
            }
        }
    }

    fn connect(
        &self,
        socket: Socket,
    ) -> Result<(UnixStream, BufReader<io::Take<UnixStream>>), ClientError> {
        let path = self.dir.path(socket);
        let stream = UnixStream::connect(&path).map_err(|source| {
            if source.kind() == io::ErrorKind::PermissionDenied {
                ClientError::Denied { path: path.clone() }
            } else {
                ClientError::Unreachable {
                    path: path.clone(),
                    source,
                }
            }
        })?;
        stream.set_read_timeout(self.timeout)?;
        let reader = BufReader::new(stream.try_clone()?.take(MAX_LINE_BYTES));
        Ok((stream, reader))
    }
}

/// One answer line. A connection that ends before the line does is one that
/// broke, as when `akoed` is killed under the request, never an answer that
/// cannot be read: it exits 69 (§FS-interfaces.1.1.1, §AR-rpc.3), and its words
/// carry `connection closed`, which ephor reads as unreachable. A line that
/// reaches the frame's limit unended is an answer that cannot be read, 70.
fn read_line(reader: &mut impl BufRead) -> Result<String, ClientError> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    if line.ends_with('\n') {
        Ok(line)
    } else if line.len() as u64 >= MAX_LINE_BYTES {
        Err(ClientError::Malformed(format!(
            "akoed's answer runs past {MAX_LINE_BYTES} bytes"
        )))
    } else {
        Err(ClientError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "connection closed before akoed answered",
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_daemon_is_unreachable_and_exits_69() {
        let dir = tempfile::tempdir().unwrap();
        let client = Client::new(SocketDir::new(dir.path()));
        let err = client.call(crate::request::StatusRequest {}).unwrap_err();
        assert!(matches!(err, ClientError::Unreachable { .. }));
        assert_eq!(err.exit_code(), 69);
    }

    #[test]
    fn a_daemon_that_closes_before_answering_is_unreachable_and_exits_69() {
        // §AR-rpc.3: an akoed killed mid-request stopped running; it is no defect.
        let dir = tempfile::tempdir().unwrap();
        let sockets = SocketDir::new(dir.path());
        let path = sockets.path(<crate::request::StatusRequest as Call>::socket());
        let listener = std::os::unix::net::UnixListener::bind(path).unwrap();
        let dies = std::thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            let mut request = String::new();
            BufReader::new(conn).read_line(&mut request).unwrap();
        });
        let err = Client::new(sockets)
            .call(crate::request::StatusRequest {})
            .unwrap_err();
        dies.join().unwrap();
        assert!(matches!(err, ClientError::Io(_)), "{err:?}");
        assert_eq!(err.exit_code(), 69);
        assert!(err.to_string().contains("connection closed"), "{err}");
    }

    #[test]
    fn an_answer_cut_off_by_a_closed_connection_broke_and_exits_69() {
        // §FS-interfaces.1.1.1: a connection that breaks exits 69, as akoed dying would.
        let dir = tempfile::tempdir().unwrap();
        let sockets = SocketDir::new(dir.path());
        let listener = std::os::unix::net::UnixListener::bind(sockets.path(Socket::Read)).unwrap();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut request = String::new();
            BufReader::new(&mut conn).read_line(&mut request).unwrap();
            conn.write_all(b"{\"ok\":").unwrap();
        });
        let err = Client::new(sockets)
            .call(crate::request::StatusRequest {})
            .unwrap_err();
        server.join().unwrap();
        assert!(matches!(err, ClientError::Io(_)), "{err:?}");
        assert_eq!(err.exit_code(), 69);
        assert!(err.to_string().contains("connection closed"), "{err}");
    }

    #[test]
    fn an_answer_past_the_frame_s_limit_cannot_be_read_and_exits_70() {
        // §FS-interfaces.1.1.1: an answer that cannot be read is no broken connection.
        let mut reader = BufReader::new(io::repeat(b'x').take(MAX_LINE_BYTES));
        let err = read_line(&mut reader).unwrap_err();
        assert!(matches!(err, ClientError::Malformed(_)), "{err:?}");
        assert_eq!(err.exit_code(), 70);
    }
}
