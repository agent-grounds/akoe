//! A GreenMail server in a container, for the mail points the network layer
//! plays on an ordinary IMAP server (§FS-interfaces.3.3, §FS-names.3.3).
//!
//! The container is started with `podman`, its IMAPS and SMTPS ports serving
//! a certificate from a CA made for the run with `openssl`, which the
//! account's `ca_file` trusts, so Akoe verifies the server as it would a real
//! one (§FS-privacy.1). Its users are the owner, `owner@example.org`, and the
//! supplier, each logging in by address. The test plays the owner's other
//! clients and the supplier on its plain ports with [`crate::plain`].
//! Dropped, the container is removed. Every address is under example.org
//! (§FS-privacy.3). The end-to-end suite's loop on GreenMail includes this
//! file too, to pair `akoed` to the container under the pinned ephor.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::plain::ready;

/// The image the layer runs, pinned.
pub const IMAGE: &str = "docker.io/greenmail/standalone:2.1.3";

/// The owner's password, as the account's secret holds it.
pub const OWNER_SECRET: &str = "app-password";

/// The supplier's address and password.
pub const SUPPLIER: (&str, &str) = ("orders@supplier.example.org", "supplier-password");

/// The users the container is started with, each with its password.
pub const USERS: [(&str, &str); 2] = [("owner@example.org", OWNER_SECRET), SUPPLIER];

/// The keystore's password inside the container.
const STORE_PASSWORD: &str = "changeit";

/// One container at a time: the tests of this binary take turns, so the
/// layer needs one of podman's locks and no more.
static ONE: Mutex<()> = Mutex::new(());

/// One running container and its ports on the loopback address.
pub struct GreenMail {
    id: String,
    _turn: MutexGuard<'static, ()>,
    /// The CA certificate the account trusts.
    pub ca: PathBuf,
    /// Plain SMTP, for delivery.
    pub smtp: u16,
    /// Plain IMAP, for the test's own sessions.
    pub imap: u16,
    /// SMTP over TLS, which Akoe sends through.
    pub smtps: u16,
    /// IMAP over TLS, which Akoe reads.
    pub imaps: u16,
}

fn run(cmd: &mut Command) -> String {
    let out = cmd.output().expect("the command runs");
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Runs `podman create`, waiting while every podman lock is held, as
/// another container or volume on the host may hold them.
fn created(create: &mut Command) -> String {
    let until = Instant::now() + Duration::from_secs(300);
    loop {
        let out = create.output().expect("podman runs");
        if out.status.success() {
            return String::from_utf8_lossy(&out.stdout).trim().to_owned();
        }
        let why = String::from_utf8_lossy(&out.stderr);
        assert!(
            why.contains("num_locks") && Instant::now() < until,
            "{create:?}: {why}"
        );
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn openssl(dir: &Path, args: &[&str]) {
    run(Command::new("openssl").current_dir(dir).args(args));
}

/// A CA and a server certificate for 127.0.0.1 in `dir`, the server's as a
/// PKCS#12 keystore the container's Java reads.
fn certificates(dir: &Path) -> PathBuf {
    let ext = dir.join("leaf.ext");
    std::fs::write(
        &ext,
        "subjectAltName=IP:127.0.0.1,DNS:localhost\nextendedKeyUsage=serverAuth\n\
         keyUsage=digitalSignature,keyEncipherment\n",
    )
    .unwrap();
    openssl(
        dir,
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "ca.key",
            "-out",
            "ca.pem",
            "-days",
            "2",
            "-subj",
            "/CN=Akoe Network Test CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=keyCertSign",
        ],
    );
    openssl(
        dir,
        &[
            "req",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "leaf.key",
            "-out",
            "leaf.csr",
            "-subj",
            "/CN=greenmail",
        ],
    );
    openssl(
        dir,
        &[
            "x509",
            "-req",
            "-in",
            "leaf.csr",
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.key",
            "-CAcreateserial",
            "-out",
            "leaf.pem",
            "-days",
            "2",
            "-extfile",
            "leaf.ext",
        ],
    );
    let pass = format!("pass:{STORE_PASSWORD}");
    openssl(
        dir,
        &[
            "pkcs12",
            "-export",
            "-in",
            "leaf.pem",
            "-inkey",
            "leaf.key",
            "-certfile",
            "ca.pem",
            "-name",
            "greenmail",
            "-out",
            "greenmail.p12",
            "-passout",
            &pass,
            "-keypbe",
            "PBE-SHA1-3DES",
            "-certpbe",
            "PBE-SHA1-3DES",
            "-macalg",
            "sha1",
        ],
    );
    dir.join("greenmail.p12")
}

impl GreenMail {
    /// Starts a container with its certificates made in `dir`, and waits
    /// until each of its users can log in on its plain IMAP port.
    pub fn start(dir: &Path) -> Self {
        let turn = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let store = certificates(dir);
        let users = format!(
            "owner:{OWNER_SECRET}@example.org,orders:{}@supplier.example.org",
            SUPPLIER.1
        );
        let opts = format!(
            "-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 \
             -Dgreenmail.tls.keystore.file=/home/greenmail/akoe.p12 \
             -Dgreenmail.tls.keystore.password={STORE_PASSWORD} \
             -Dgreenmail.users={users} -Dgreenmail.users.login=email"
        );
        let mut create = Command::new("podman");
        create.args(["create", "--rm"]);
        for port in [3025, 3143, 3465, 3993] {
            create.args(["-p", &format!("127.0.0.1::{port}")]);
        }
        create.args(["-e", &format!("GREENMAIL_OPTS={opts}"), IMAGE]);
        let id = created(&mut create);
        let target = format!("{id}:/home/greenmail/akoe.p12");
        run(Command::new("podman").args(["cp", store.to_str().unwrap(), &target]));
        run(Command::new("podman").args(["start", &id]));
        let port = |p: u16| -> u16 {
            let out = run(Command::new("podman").args(["port", &id, &p.to_string()]));
            let first = out.lines().next().unwrap_or_default();
            first.rsplit(':').next().unwrap().parse().unwrap()
        };
        let g = Self {
            ca: dir.join("ca.pem"),
            smtp: port(3025),
            imap: port(3143),
            smtps: port(3465),
            imaps: port(3993),
            id,
            _turn: turn,
        };
        ready(g.imap, &USERS);
        g
    }
}

impl Drop for GreenMail {
    fn drop(&mut self) {
        // Removed before the next test's turn, so its lock is free again.
        let _ = Command::new("podman")
            .args(["rm", "--force", &self.id])
            .output();
    }
}
