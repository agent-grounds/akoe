//! Test helpers for every layer: scripted IMAP and SMTP peers, temporary
//! daemons and ephor request builders (§AR-crates.1, §AR-testing.4). A
//! dev-dependency only. The mail peers are here (§AR-testing.3), and
//! [`akoed::Akoed`] runs the built daemon in a temporary home for the
//! integration and end-to-end suites (§AR-testing.4.1).
//!
//! The peers speak TLS with a certificate from a [`TestCa`] the test makes,
//! and log every command they receive, so a test counts submissions and
//! asserts that a read changed nothing on the server (§AR-testing.3). Fixtures
//! use example.org and example.com and names like Ana, Bo and Cy, never
//! anything real (§FS-privacy.3).
//!
//! A test that is not async, such as one running the built daemon, serves
//! the peers from a thread of their own through [`Served`].
//!
//! For the thin clients, built before the daemon (§AR-crates.2): [`stub`] is a
//! stub `akoed` on temporary sockets, [`ephor`] builds the requests ephor
//! writes to `akoe-forge`, and [`ephor_schema`] holds every answer to ephor's
//! vendored schemas (§AR-testing.6).
//!
//! [`skip`] says that a test skipped where a plain `cargo test --workspace`
//! shows it, past the harness's capture (§AR-testing.9.2.2).

pub mod akoed;
mod conn;
pub mod ephor;
pub mod ephor_schema;
pub mod fixture;
pub mod imap;
mod log;
mod proto;
mod sasl;
pub mod served;
pub mod skip;
pub mod smtp;
pub mod stub;
pub mod tls;

pub use akoed::{Akoed, FakeAccount, HarnessError};
pub use conn::Security;
pub use fixture::Mail;
pub use imap::{ImapConfig, ImapPeer};
pub use log::{CommandLog, Logged};
pub use served::Served;
pub use smtp::{SmtpConfig, SmtpPeer};
pub use tls::TestCa;
