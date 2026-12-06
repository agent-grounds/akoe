//! A stub `akoed`: the three sockets in a temporary directory, answering what a
//! test scripts and recording every request, so the thin clients are built
//! and tested before the daemon lands (§AR-crates.2, §AR-rpc.1).
//!
//! It frames as `akoed` does, one request line and one answer line per
//! connection, and grants by socket as `akoed` does: a method that arrives on
//! a socket that does not answer it is answered `wrong-socket` and consumes no
//! scripted answer (§AR-rpc.1, §AR-overview.2). A method with nothing scripted
//! is answered `internal`, so a test that forgot an answer fails loudly. `pair`
//! is played from a [`PairScript`], recording the client's replies.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use akoe_rpc::answer_admin::{PairAnswer, PairProgress, PairReply};
use akoe_rpc::frame::{self, Answer, ClientLine, StreamLine};
use akoe_rpc::views::Done;
use akoe_rpc::{Call, Method, Request, RpcError, Socket, SocketDir};

/// How long the stub waits for a client's next line before giving up on it.
const CLIENT_LINE_TIMEOUT: Duration = Duration::from_secs(10);

/// How often an idle accept loop looks for a stop.
const IDLE_POLL: Duration = Duration::from_millis(2);

/// One request as the stub received it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// The socket it arrived on.
    pub socket: Socket,
    /// The line as written, newline included.
    pub line: String,
    /// The request, where `akoed` could have read it.
    pub request: Option<Request>,
}

/// What `pair` plays: progress lines, each awaiting the client's reply where
/// it asks a question, then the final answer (§AR-rpc.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairScript {
    /// The progress lines, in order.
    pub steps: Vec<PairProgress>,
    /// The final answer, or the error that ends the pairing.
    pub end: Result<PairAnswer, RpcError>,
}

#[derive(Debug)]
enum Scripted {
    Line(String),
    Bytes(Vec<u8>),
    Silent,
    Pair(Box<PairScript>),
}

#[derive(Debug, Default)]
struct State {
    script: HashMap<Method, VecDeque<Scripted>>,
    received: Vec<Received>,
    pair_replies: Vec<PairReply>,
}

#[derive(Debug, Default)]
struct Shared {
    stop: AtomicBool,
    state: Mutex<State>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A stub `akoed` listening on `read.sock`, `send.sock` and `admin.sock` in a
/// temporary directory, which it removes when dropped.
#[derive(Debug)]
pub struct StubDaemon {
    dir: tempfile::TempDir,
    shared: Arc<Shared>,
    threads: Vec<thread::JoinHandle<()>>,
}

impl StubDaemon {
    /// Binds the three sockets and starts answering.
    pub fn start() -> io::Result<Self> {
        let dir = tempfile::Builder::new().prefix("akoe-stub").tempdir()?;
        let shared = Arc::new(Shared::default());
        let sockets = SocketDir::new(dir.path());
        let mut threads = Vec::new();
        for socket in Socket::ALL {
            let listener = UnixListener::bind(sockets.path(socket))?;
            listener.set_nonblocking(true)?;
            let shared = Arc::clone(&shared);
            threads.push(thread::spawn(move || serve(&listener, socket, &shared)));
        }
        Ok(Self {
            dir,
            shared,
            threads,
        })
    }

    /// The socket directory, for a client or for `AKOE_SOCKET_DIR`.
    pub fn socket_dir(&self) -> SocketDir {
        SocketDir::new(self.dir.path())
    }

    /// The directory the sockets are in.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Scripts the next answer to `C`'s method.
    pub fn answer<C: Call>(&self, answer: Result<C::Answer, RpcError>) {
        let line = frame::encode_answer(&Answer::from(answer));
        self.push(C::METHOD, Scripted::Line(line));
    }

    /// Scripts `{"ok": answer}` for `C`'s method.
    pub fn ok<C: Call>(&self, answer: C::Answer) {
        self.answer::<C>(Ok(answer));
    }

    /// Scripts `{"error": error}` for `C`'s method.
    pub fn error<C: Call>(&self, error: RpcError) {
        self.answer::<C>(Err(error));
    }

    /// Scripts a raw answer line for `method`, such as one no client can read.
    pub fn raw(&self, method: Method, line: &str) {
        let mut line = line.to_owned();
        if !line.ends_with('\n') {
            line.push('\n');
        }
        self.push(method, Scripted::Line(line));
    }

    /// Scripts `bytes` as `method`'s answer, written as they are, with no
    /// newline added, before the connection closes: an answer cut off part
    /// way through, or one that is not UTF-8.
    pub fn bytes(&self, method: Method, bytes: &[u8]) {
        self.push(method, Scripted::Bytes(bytes.to_vec()));
    }

    /// Scripts a connection to `method` that is closed without an answer.
    pub fn silent(&self, method: Method) {
        self.push(method, Scripted::Silent);
    }

    /// Scripts the next `pair`.
    pub fn pair(&self, script: PairScript) {
        self.push(Method::Pair, Scripted::Pair(Box::new(script)));
    }

    /// Every connection's request, in arrival order.
    pub fn received(&self) -> Vec<Received> {
        self.shared.state().received.clone()
    }

    /// Every request that could be read, in arrival order.
    pub fn requests(&self) -> Vec<Request> {
        self.received()
            .into_iter()
            .filter_map(|r| r.request)
            .collect()
    }

    /// The client's replies to `pair`'s questions, in order.
    pub fn pair_replies(&self) -> Vec<PairReply> {
        self.shared.state().pair_replies.clone()
    }

    /// Takes every permission off `socket`, so connecting is refused as the
    /// admin socket refuses anyone but Akoe's user (§AR-overview.2).
    pub fn deny(&self, socket: Socket) -> io::Result<()> {
        self.set_mode(socket, 0o000)
    }

    /// Gives `socket` back its own mode.
    pub fn allow(&self, socket: Socket) -> io::Result<()> {
        self.set_mode(socket, socket.mode())
    }

    fn set_mode(&self, socket: Socket, mode: u32) -> io::Result<()> {
        let path = self.socket_dir().path(socket);
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }

    fn push(&self, method: Method, scripted: Scripted) {
        self.shared
            .state()
            .script
            .entry(method)
            .or_default()
            .push_back(scripted);
    }
}

impl Drop for StubDaemon {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn serve(listener: &UnixListener, socket: Socket, shared: &Shared) {
    while !shared.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                // A client that goes away mid-request is its own test's failure.
                let _ = handle(&stream, socket, shared);
            }
            Err(_) => thread::sleep(IDLE_POLL),
        }
    }
}

fn handle(stream: &UnixStream, socket: Socket, shared: &Shared) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(CLIENT_LINE_TIMEOUT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let decoded = frame::decode_request(&line);
    let scripted = {
        let mut state = shared.state();
        state.received.push(Received {
            socket,
            line: line.clone(),
            request: decoded.as_ref().ok().cloned(),
        });
        match decoded {
            Err(e) => error_line(e),
            Ok(r) if r.method().socket() != socket => {
                error_line(RpcError::wrong_socket(r.method(), socket))
            }
            Ok(r) => state
                .script
                .get_mut(&r.method())
                .and_then(VecDeque::pop_front)
                .unwrap_or_else(|| {
                    error_line(RpcError::internal(format!(
                        "the stub daemon has no answer scripted for {}",
                        r.method()
                    )))
                }),
        }
    };
    let mut writer = stream;
    match scripted {
        Scripted::Line(l) => writer.write_all(l.as_bytes()),
        Scripted::Bytes(b) => writer.write_all(&b),
        Scripted::Silent => Ok(()),
        Scripted::Pair(script) => play_pair(*script, &mut reader, writer, shared),
    }
}

fn error_line(e: RpcError) -> Scripted {
    Scripted::Line(frame::encode_answer::<Done>(&Answer::Error(e)))
}

type PairLine = StreamLine<PairProgress, PairAnswer>;

fn play_pair(
    script: PairScript,
    reader: &mut impl BufRead,
    mut writer: &UnixStream,
    shared: &Shared,
) -> io::Result<()> {
    for step in script.steps {
        let asks = matches!(
            step,
            PairProgress::Prompt { .. } | PairProgress::Choice(_) | PairProgress::Confirm { .. }
        );
        writer.write_all(frame::line(&PairLine::Progress(step)).as_bytes())?;
        if asks {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let reply: ClientLine<PairReply> = serde_json::from_str(line.trim_end())
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            let ClientLine::Answer(reply) = reply;
            shared.state().pair_replies.push(reply);
        }
    }
    let end = match script.end {
        Ok(answer) => PairLine::Ok(answer),
        Err(e) => PairLine::Error(e),
    };
    writer.write_all(frame::line(&end).as_bytes())
}
