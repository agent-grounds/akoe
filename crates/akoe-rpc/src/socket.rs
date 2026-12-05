//! The three sockets, which method each grants, and where they live
//! (§AR-overview.2, §AR-rpc.2).
//!
//! The socket, not the method name, is what grants: `read.sock` (group
//! `akoe-read`), `send.sock` (group `akoe-send`) and `admin.sock` (Akoe's user
//! alone). They live in `/run/akoe/`; a test, or a site, names another
//! directory, which the clients read from `AKOE_SOCKET_DIR`.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The environment variable that names the socket directory for the clients.
pub const AKOE_SOCKET_DIR: &str = "AKOE_SOCKET_DIR";

/// The directory systemd creates for `akoed`'s sockets (§AR-overview.2).
pub const DEFAULT_SOCKET_DIR: &str = "/run/akoe";

/// One of `akoed`'s sockets (§AR-overview.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Socket {
    /// `read.sock`, mode `0660`, group `akoe-read`.
    Read,
    /// `send.sock`, mode `0660`, group `akoe-send`.
    Send,
    /// `admin.sock`, mode `0600`, Akoe's user alone.
    Admin,
}

impl Socket {
    /// Every socket.
    pub const ALL: [Socket; 3] = [Socket::Read, Socket::Send, Socket::Admin];

    /// Its file name in the socket directory.
    pub fn file_name(self) -> &'static str {
        match self {
            Socket::Read => "read.sock",
            Socket::Send => "send.sock",
            Socket::Admin => "admin.sock",
        }
    }

    /// Its file mode (§AR-overview.2).
    pub fn mode(self) -> u32 {
        match self {
            Socket::Read | Socket::Send => 0o660,
            Socket::Admin => 0o600,
        }
    }

    /// The group that may connect, where one may (§AR-overview.2).
    pub fn group(self) -> Option<&'static str> {
        match self {
            Socket::Read => Some("akoe-read"),
            Socket::Send => Some("akoe-send"),
            Socket::Admin => None,
        }
    }
}

/// The directory the sockets live in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketDir(PathBuf);

impl SocketDir {
    /// The sockets in `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self(dir.into())
    }

    /// `AKOE_SOCKET_DIR` where it is set and not empty, `/run/akoe` otherwise.
    pub fn from_env() -> Self {
        match std::env::var_os(AKOE_SOCKET_DIR) {
            Some(d) if !d.is_empty() => Self(d.into()),
            _ => Self(DEFAULT_SOCKET_DIR.into()),
        }
    }

    /// The directory.
    pub fn dir(&self) -> &Path {
        &self.0
    }

    /// The path of `socket`.
    pub fn path(&self, socket: Socket) -> PathBuf {
        self.0.join(socket.file_name())
    }
}

impl Default for SocketDir {
    fn default() -> Self {
        Self(DEFAULT_SOCKET_DIR.into())
    }
}

/// A method of the protocol (§AR-rpc.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// `messages`, read.
    Messages,
    /// `thread`, read.
    Thread,
    /// `operation`, read.
    Operation,
    /// `wait`, read.
    Wait,
    /// `status`, read.
    Status,
    /// `attention`, read.
    Attention,
    /// `config-show`, read.
    ConfigShow,
    /// `config-sources`, read.
    ConfigSources,
    /// `reply`, send.
    Reply,
    /// `send`, send.
    Send,
    /// `settle`, send.
    Settle,
    /// `pair`, admin; the one method that streams.
    Pair,
    /// `retire`, admin.
    Retire,
    /// `purge`, admin.
    Purge,
    /// `resolve`, admin.
    Resolve,
    /// `ack-gap`, admin.
    AckGap,
    /// `reset-identity`, admin.
    ResetIdentity,
    /// `backup`, admin.
    Backup,
    /// `restore`, admin.
    Restore,
    /// `release-restore`, admin.
    ReleaseRestore,
    /// `reload`, admin.
    Reload,
}

impl Method {
    /// Every method, in the order of §AR-rpc.2's table.
    pub const ALL: [Method; 21] = [
        Method::Messages,
        Method::Thread,
        Method::Operation,
        Method::Wait,
        Method::Status,
        Method::Attention,
        Method::ConfigShow,
        Method::ConfigSources,
        Method::Reply,
        Method::Send,
        Method::Settle,
        Method::Pair,
        Method::Retire,
        Method::Purge,
        Method::Resolve,
        Method::AckGap,
        Method::ResetIdentity,
        Method::Backup,
        Method::Restore,
        Method::ReleaseRestore,
        Method::Reload,
    ];

    /// Its name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Method::Messages => "messages",
            Method::Thread => "thread",
            Method::Operation => "operation",
            Method::Wait => "wait",
            Method::Status => "status",
            Method::Attention => "attention",
            Method::ConfigShow => "config-show",
            Method::ConfigSources => "config-sources",
            Method::Reply => "reply",
            Method::Send => "send",
            Method::Settle => "settle",
            Method::Pair => "pair",
            Method::Retire => "retire",
            Method::Purge => "purge",
            Method::Resolve => "resolve",
            Method::AckGap => "ack-gap",
            Method::ResetIdentity => "reset-identity",
            Method::Backup => "backup",
            Method::Restore => "restore",
            Method::ReleaseRestore => "release-restore",
            Method::Reload => "reload",
        }
    }

    /// The method named `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// The one socket that answers it (§AR-rpc.2).
    pub fn socket(self) -> Socket {
        use Method::*;
        match self {
            Messages | Thread | Operation | Wait | Status | Attention | ConfigShow
            | ConfigSources => Socket::Read,
            Reply | Send | Settle => Socket::Send,
            Pair | Retire | Purge | Resolve | AckGap | ResetIdentity | Backup | Restore
            | ReleaseRestore | Reload => Socket::Admin,
        }
    }

    /// Whether it writes progress lines before its answer (§AR-rpc.1).
    pub fn streams(self) -> bool {
        self == Method::Pair
    }
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_method_on_the_socket_the_table_gives() {
        // §AR-overview.2: settle is on send.sock, because it acts at the network.
        let read: Vec<_> = Method::ALL
            .into_iter()
            .filter(|m| m.socket() == Socket::Read)
            .collect();
        assert_eq!(read.len(), 8);
        assert_eq!(Method::Settle.socket(), Socket::Send);
        assert_eq!(Method::Reply.socket(), Socket::Send);
        assert_eq!(Method::Resolve.socket(), Socket::Admin);
        for m in Method::ALL {
            assert_eq!(Method::from_name(m.name()), Some(m));
        }
        assert_eq!(Method::from_name("config show"), None);
        assert!(Method::Pair.streams() && !Method::Messages.streams());
    }

    #[test]
    fn paths_and_modes() {
        let d = SocketDir::new("/tmp/x");
        assert_eq!(d.path(Socket::Send), PathBuf::from("/tmp/x/send.sock"));
        assert_eq!(
            SocketDir::default().path(Socket::Read),
            PathBuf::from("/run/akoe/read.sock")
        );
        assert_eq!(Socket::Admin.mode(), 0o600);
        assert_eq!(Socket::Read.group(), Some("akoe-read"));
    }
}
