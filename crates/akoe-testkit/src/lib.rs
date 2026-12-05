//! Test helpers for every layer: scripted IMAP and SMTP peers, temporary
//! daemons and ephor request builders (§AR-crates.1, §AR-testing.4). A
//! dev-dependency only. The mail peers are here (§AR-testing.3); the
//! temporary daemons and the request builders land with the daemon.
//!
//! The peers speak TLS with a certificate from a [`TestCa`] the test makes,
//! and log every command they receive, so a test counts submissions and
//! asserts that a read changed nothing on the server (§AR-testing.3). Fixtures
//! use example.org and example.com and names like Ana, Bo and Cy, never
//! anything real (§FS-privacy.3).

mod conn;
pub mod fixture;
pub mod imap;
mod log;
mod proto;
mod sasl;
pub mod smtp;
pub mod tls;

pub use conn::Security;
pub use fixture::Mail;
pub use imap::{ImapConfig, ImapPeer};
pub use log::{CommandLog, Logged};
pub use smtp::{SmtpConfig, SmtpPeer};
pub use tls::TestCa;
