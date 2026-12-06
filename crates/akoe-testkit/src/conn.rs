//! One connection as a scripted peer serves it: plain TCP until TLS starts,
//! implicitly or by `STARTTLS`, then TLS with the test CA's certificate, read
//! line by line (§AR-testing.3, §FS-privacy.1).

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf,
};
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// The longest command line a peer reads; a longer one ends the connection.
const MAX_LINE: u64 = 1 << 20;

/// How a peer secures its connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    /// TLS from the first byte, as on ports 993 and 465.
    Implicit,
    /// Plain until the client asks for `STARTTLS`, which the peer offers.
    StartTls,
    /// Plain, with no `STARTTLS` offered: a server a client must refuse.
    Plain,
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// A peer's side of one connection.
pub(crate) struct Conn {
    io: Option<BufReader<Stream>>,
    acceptor: TlsAcceptor,
}

impl Conn {
    /// Takes an accepted socket, starting TLS at once when `security` is
    /// implicit.
    pub(crate) async fn accept(
        tcp: TcpStream,
        acceptor: TlsAcceptor,
        security: Security,
    ) -> io::Result<Self> {
        let stream = if security == Security::Implicit {
            Stream::Tls(Box::new(acceptor.accept(tcp).await?))
        } else {
            Stream::Plain(tcp)
        };
        Ok(Self {
            io: Some(BufReader::new(stream)),
            acceptor,
        })
    }

    fn io(&mut self) -> io::Result<&mut BufReader<Stream>> {
        self.io
            .as_mut()
            .ok_or_else(|| io::Error::other("the connection is closed"))
    }

    /// Whether TLS is up.
    pub(crate) fn is_tls(&self) -> bool {
        matches!(self.io.as_ref().map(|b| b.get_ref()), Some(Stream::Tls(_)))
    }

    /// Upgrades a plain connection after `STARTTLS` was answered.
    pub(crate) async fn start_tls(&mut self) -> io::Result<()> {
        let io = self
            .io
            .take()
            .ok_or_else(|| io::Error::other("the connection is closed"))?;
        if !io.buffer().is_empty() {
            return Err(io::Error::other("plaintext after STARTTLS"));
        }
        match io.into_inner() {
            Stream::Plain(tcp) => {
                let tls = self.acceptor.accept(tcp).await?;
                self.io = Some(BufReader::new(Stream::Tls(Box::new(tls))));
                Ok(())
            }
            Stream::Tls(_) => Err(io::Error::other("TLS is already up")),
        }
    }

    /// Reads one line without its line ending; `None` at the end of the stream.
    pub(crate) async fn read_line(&mut self) -> io::Result<Option<Vec<u8>>> {
        let mut line = Vec::new();
        let n = self
            .io()?
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)
            .await?;
        if n == 0 {
            return Ok(None);
        }
        if line.last() != Some(&b'\n') {
            return Err(io::Error::other("a line with no end"));
        }
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        Ok(Some(line))
    }

    /// Reads exactly `n` bytes, as an IMAP literal.
    pub(crate) async fn read_exact(&mut self, n: usize) -> io::Result<Vec<u8>> {
        let mut buf = vec![0; n];
        self.io()?.read_exact(&mut buf).await?;
        Ok(buf)
    }

    /// Writes and flushes.
    pub(crate) async fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let io = self.io()?;
        io.write_all(bytes).await?;
        io.flush().await
    }

    /// Never answers again: reads and drops whatever comes until the client
    /// goes away, which is how a peer that "never answers" behaves.
    pub(crate) async fn hang(&mut self) {
        let Ok(io) = self.io() else { return };
        let mut sink = [0u8; 4096];
        while let Ok(n) = io.read(&mut sink).await {
            if n == 0 {
                break;
            }
        }
    }
}
