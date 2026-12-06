//! The end-to-end suite: the built `akoed` on fake accounts, driven only
//! through `akoe-forge` and `akoe` as ephor and programs drive it. Each test
//! plays the example of the FS point it cites.
//!
//! - [`mail`] plays the mail points on a synthetic IMAP account.
//! - The `sending` files play the send path; [`sending`] is their world, a
//!   synthetic IMAP account on the fake network.
//! - [`streams`] plays a keeper's streams on a fake WhatsApp account.
//! - [`kill`] kills `akoed` at every kill point.
//! - The `loop_` files play the ephor loop against the pinned ephor;
//!   [`loop_world`] is their world. [`loop_greenmail`] plays it with `mail-me`
//!   on the network layer's GreenMail container, whose harness, [`greenmail`]
//!   and [`plain`], it includes from `tests/network/` (§FS-loop).
//! - [`programs`] plays the command line for programs and people, their exits
//!   and a restored account (§FS-interfaces.4, §FS-interfaces.7,
//!   §FS-record.2.3), and installs the packaging in a container when asked to
//!   (§FS-privacy.2.2); [`printer`] prints the ten-source fixture
//!   (§FS-interfaces.2.3); [`privacy`] scans a session's log and the
//!   repository (§FS-privacy.2.3, §FS-privacy.3); [`surface`] holds the
//!   workspace to its three programs (§FS-interfaces.6).

#[path = "../network/greenmail.rs"]
mod greenmail;
mod kill;
mod loop_attention;
mod loop_contract;
mod loop_conversation;
mod loop_ephor;
mod loop_five_cases;
mod loop_greenmail;
mod loop_keys;
mod loop_lease;
mod loop_own;
mod loop_pin;
mod loop_placement;
mod loop_retire;
mod loop_script;
mod loop_settle;
mod loop_site;
mod loop_slow;
mod loop_turns;
mod loop_unknown;
mod loop_vouch;
mod loop_world;
mod mail;
#[path = "../network/plain.rs"]
mod plain;
mod printer;
mod privacy;
mod programs;
mod sending;
mod sending_five_cases;
mod sending_kill;
mod sending_never;
mod sending_outcomes;
mod sending_programs;
mod sending_refusals;
mod sending_unknown;
mod streams;
mod surface;

use akoe_rpc::exit;

#[test]
fn the_exit_codes_programs_read_are_fixed() {
    // §FS-interfaces.4: a program that reads only the exit code never takes unknown for success.
    let table = [
        (exit::OK, 0),
        (exit::REFUSED, 2),
        (exit::REJECTED, 3),
        (exit::CANNOT_VOUCH, 4),
        (exit::NOT_FOUND, 5),
        (exit::UNKNOWN, 6),
        (exit::UNREACHABLE, 69),
        (exit::NOTHING_NEW, 75),
    ];
    for (code, spec) in table {
        assert_eq!(code, spec);
    }
}
