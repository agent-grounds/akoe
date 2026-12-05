//! The mail adapter: IMAP read with `EXAMINE` and `BODY.PEEK`, SMTP submission
//! with no retry, settle by `MOVE` (§AR-networks.4, §AR-crates.1). A stub: the
//! adapter lands with step 2 of §AR-crates.2.
//!
//! It implements `akoe_net::{Reader, Sender, Settler}` on async-imap, lettre and
//! mail-parser over rustls with ring, and no library type crosses those traits
//! (§FS-interfaces.6). Its conformance run uses `akoe-testkit`'s scripted IMAP
//! and SMTP peers (§AR-testing.3).
