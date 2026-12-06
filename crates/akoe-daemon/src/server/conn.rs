//! One connection's lines: the request, the answer, and for `pair` the
//! progress objects and the person's answers between them (§AR-rpc.1,
//! §AR-rpc.1.1).

use std::io;
use std::time::Duration;

use akoe_rpc::RpcError;
use akoe_rpc::answer_admin::{PairAnswer, PairProgress, PairReply};
use akoe_rpc::frame::{self, ClientLine, MAX_LINE_BYTES, StreamLine};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

/// How long a client may take to write its request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a person may take to answer one of `pair`'s questions.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(600);

/// One client connection.
pub struct Conn {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
}

impl Conn {
    /// The connection over `stream`.
    pub fn new(stream: UnixStream) -> Self {
        let (r, w) = stream.into_split();
        Self {
            reader: BufReader::new(r),
            writer: w,
        }
    }

    /// The request line as bytes, or none when the client wrote nothing. It
    /// is read only then as UTF-8, so a line the frame's limit cuts, or one
    /// that is not UTF-8, is answered rather than dropped (§AR-rpc.3.3).
    pub async fn request_line(&mut self) -> io::Result<Option<Vec<u8>>> {
        self.line(REQUEST_TIMEOUT).await
    }

    async fn line(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        let mut line = Vec::new();
        let mut limited = (&mut self.reader).take(MAX_LINE_BYTES);
        match tokio::time::timeout(timeout, limited.read_until(b'\n', &mut line)).await {
            Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "no line came")),
            Ok(Ok(0)) => Ok(None),
            Ok(Ok(_)) => Ok(Some(line)),
            Ok(Err(e)) => Err(e),
        }
    }

    /// Writes one line, newline included, and flushes it.
    pub async fn write_line(&mut self, line: &str) -> io::Result<()> {
        self.writer.write_all(line.as_bytes()).await?;
        self.writer.flush().await
    }

    /// The connection as `pair` speaks on it.
    pub fn pair(&mut self) -> PairIo<'_> {
        PairIo { conn: self }
    }
}

type PairLine = StreamLine<PairProgress, PairAnswer>;

/// `pair`'s side of its connection: progress out, the person's answers in
/// (§AR-rpc.1.1).
pub struct PairIo<'c> {
    conn: &'c mut Conn,
}

impl PairIo<'_> {
    /// Writes a progress object that asks nothing, such as a QR payload.
    pub async fn progress(&mut self, p: PairProgress) -> Result<(), RpcError> {
        let line = frame::line(&PairLine::Progress(p));
        self.conn
            .write_line(&line)
            .await
            .map_err(|_| RpcError::internal("the client left during pairing"))
    }

    /// Writes a `prompt`, `choice` or `confirm` and waits for the person's
    /// answer on the same connection.
    pub async fn ask(&mut self, p: PairProgress) -> Result<PairReply, RpcError> {
        self.progress(p).await?;
        let line = match self.conn.line(ANSWER_TIMEOUT).await {
            Ok(Some(line)) => line,
            _ => return Err(RpcError::internal("no answer came during pairing")),
        };
        let ClientLine::Answer(reply) = serde_json::from_slice(&line)
            .map_err(|e| RpcError::internal(format!("the answer cannot be read: {e}")))?;
        Ok(reply)
    }

    /// The final line of the stream.
    pub(crate) fn end(result: Result<PairAnswer, RpcError>) -> String {
        frame::line(&match result {
            Ok(a) => PairLine::Ok(a),
            Err(e) => PairLine::Error(e),
        })
    }
}
