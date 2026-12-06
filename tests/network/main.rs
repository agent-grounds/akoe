//! The network layer: the built `akoed` against test servers, here a
//! GreenMail container for mail ([`greenmail`]), driven through `akoe-forge`
//! and `akoe` as the end-to-end suite drives it. GreenMail proves ordinary
//! IMAP only; Gmail waits for a Gmail test account (§FS-interfaces.3.3).
//!
//! It runs nightly and before a release, never on every push: unless
//! `AKOE_NETWORK_TESTS=1`, each test says it is skipped and passes without
//! starting anything. With it, `podman` and `openssl` must be installed and
//! the image [`greenmail::IMAGE`] pullable.

mod greenmail;
mod mail;

/// Whether the network layer runs: `AKOE_NETWORK_TESTS=1`.
pub fn enabled() -> bool {
    let on = std::env::var("AKOE_NETWORK_TESTS").is_ok_and(|v| v == "1");
    if !on {
        eprintln!("skipped: the network layer runs with AKOE_NETWORK_TESTS=1");
    }
    on
}
