//! Test helpers for every layer: scripted IMAP and SMTP peers, temporary
//! daemons and ephor request builders (§AR-crates.1, §AR-testing.4). A stub:
//! the peers land with step 2 of §AR-crates.2. A dev-dependency only.
//!
//! The peers log every command they receive, so a test counts submissions and
//! asserts that a read changed nothing on the server (§AR-testing.3). Fixtures
//! use example.org and example.com and names like Ana, Bo and Cy, never
//! anything real (§FS-privacy.3).
