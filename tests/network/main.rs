//! The network layer: the built `akoed` against test servers, here a
//! GreenMail container for mail ([`greenmail`]), driven through `akoe-forge`
//! and `akoe` as the end-to-end suite drives it. GreenMail proves ordinary
//! IMAP only; Gmail waits for a Gmail test account (§FS-interfaces.3.3).
//!
//! It runs nightly and before a release, never on every push: unless
//! `AKOE_NETWORK_TESTS=1`, each test of a container says it is skipped,
//! beside its `ok` (§AR-testing.9.2.2), and passes without starting anything.
//! With it, `podman` and `openssl` must be installed and the image
//! [`greenmail::IMAGE`] pullable. The harness's own tests, of how it waits
//! for a container (§AR-testing.9.2.1, [`ready`]) and of how a skip shows,
//! need at most the loopback address, and run on every push.
//!
//! [`greenmail`] and [`plain`] are shared with the end-to-end suite, whose
//! loop on GreenMail pairs `akoed` to the container and lets the pinned ephor
//! drive it (§FS-loop); they hold no test of their own, so each runs once.

mod greenmail;
mod mail;
mod plain;
mod ready;

/// Whether the network layer runs: `AKOE_NETWORK_TESTS=1`.
pub fn enabled() -> bool {
    let on = std::env::var("AKOE_NETWORK_TESTS").is_ok_and(|v| v == "1");
    if !on {
        akoe_testkit::skip::say("skipped: the network layer runs with AKOE_NETWORK_TESTS=1");
    }
    on
}

#[test]
fn a_layer_with_its_switch_unset_says_it_skipped_beside_its_ok() {
    // §AR-testing.9.2.2: a container test that started nothing says so in a plain run.
    let test = "mail::s_moves_a_greenmail_thread_to_archive_and_a_later_reply_arrives_in_it";
    let shown = akoe_testkit::skip::rerun(test, &["AKOE_NETWORK_TESTS"]);
    assert!(
        shown.contains("skipped: the network layer runs with AKOE_NETWORK_TESTS=1"),
        "{shown}"
    );
}
