//! Test helpers for every layer: scripted IMAP and SMTP peers, temporary
//! daemons and ephor request builders (§AR-crates.1, §AR-testing.4). A
//! dev-dependency only.
//!
//! The peers log every command they receive, so a test counts submissions and
//! asserts that a read changed nothing on the server (§AR-testing.3). Fixtures
//! use example.org and example.com and names like Ana, Bo and Cy, never
//! anything real (§FS-privacy.3).
//!
//! For the thin clients, built before the daemon (§AR-crates.2): [`stub`] is a
//! stub `akoed` on temporary sockets, [`ephor`] builds the requests ephor
//! writes to `akoe-forge`, and [`ephor_schema`] holds every answer to ephor's
//! vendored schemas (§AR-testing.6).

pub mod ephor;
pub mod ephor_schema;
pub mod stub;
