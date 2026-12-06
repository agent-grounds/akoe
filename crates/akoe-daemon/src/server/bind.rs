//! Opening the three sockets in the socket directory, each with its mode and
//! group (§AR-overview.2).
//!
//! A socket is bound under a hidden name, given its mode and group, and only
//! then renamed into place, so no client meets it with looser permissions and
//! a socket's path appearing means it is ready (§AR-overview.2.1). A socket
//! left by a daemon that died stays until this one replaces it here, last, so
//! its path alone says nothing; one a live daemon answers on stops the start.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use akoe_rpc::{Socket, SocketDir};
use tokio::net::UnixListener;

use crate::log::Line;

/// The three listeners, one per socket.
#[derive(Debug)]
pub struct Listeners {
    /// Each socket and its listener.
    pub sockets: Vec<(Socket, UnixListener, PathBuf)>,
}

/// Why a socket could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    /// Another `akoed` answers there.
    #[error("{0}: another akoed is answering on it")]
    Taken(PathBuf),
    /// The socket could not be made.
    #[error("{path}: {source}")]
    Io {
        /// The socket's path.
        path: PathBuf,
        /// The error.
        source: io::Error,
    },
}

/// Opens `read.sock`, `send.sock` and `admin.sock` in `dir`, creating the
/// directory if it is missing.
pub fn bind_all(dir: &SocketDir) -> Result<Listeners, BindError> {
    let io_at = |path: &Path| {
        let path = path.to_owned();
        move |source| BindError::Io { path, source }
    };
    std::fs::create_dir_all(dir.dir()).map_err(io_at(dir.dir()))?;
    let mut sockets = Vec::new();
    for socket in Socket::ALL {
        let path = dir.path(socket);
        if path.exists() {
            if std::os::unix::net::UnixStream::connect(&path).is_ok() {
                return Err(BindError::Taken(path));
            }
            std::fs::remove_file(&path).map_err(io_at(&path))?;
        }
        let hidden = dir.dir().join(format!(".{}.new", socket.file_name()));
        let _ = std::fs::remove_file(&hidden);
        let listener = UnixListener::bind(&hidden).map_err(io_at(&hidden))?;
        std::fs::set_permissions(&hidden, std::fs::Permissions::from_mode(socket.mode()))
            .map_err(io_at(&hidden))?;
        if let Some(group) = socket.group() {
            set_group(&hidden, group);
        }
        std::fs::rename(&hidden, &path).map_err(io_at(&path))?;
        sockets.push((socket, listener, path));
    }
    Ok(Listeners { sockets })
}

/// Gives the socket its group where the host has it; a test's host has none,
/// and the socket keeps the daemon's own group (§AR-testing.4).
fn set_group(path: &Path, group: &'static str) {
    let Some(gid) = group_id(group) else {
        return;
    };
    if std::os::unix::fs::chown(path, None, Some(gid)).is_err() {
        Line::new("socket group not set").outcome(group).warn();
    }
}

/// The id of `group` in `/etc/group`.
fn group_id(group: &str) -> Option<u32> {
    let text = std::fs::read_to_string("/etc/group").ok()?;
    text.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        let _password = fields.next()?;
        let gid = fields.next()?;
        (name == group).then(|| gid.parse().ok()).flatten()
    })
}

/// Removes the socket files, as `akoed` stops.
pub fn remove_all(listeners: &[PathBuf]) {
    for path in listeners {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sockets_appear_with_their_modes_and_a_live_one_is_not_taken_over() {
        // §AR-overview.2: read and send 0660, admin 0600.
        let dir = tempfile::tempdir().unwrap();
        let sockets = SocketDir::new(dir.path().join("run"));
        let l = bind_all(&sockets).unwrap();
        for socket in Socket::ALL {
            let mode = std::fs::metadata(sockets.path(socket))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, socket.mode());
        }
        assert!(matches!(bind_all(&sockets), Err(BindError::Taken(_))));
        let paths: Vec<PathBuf> = l.sockets.iter().map(|(_, _, p)| p.clone()).collect();
        drop(l);
        // A socket whose daemon died is replaced.
        bind_all(&sockets).unwrap();
        remove_all(&paths);
    }
}
