//! The end-to-end suite: the built `akoed` on fake accounts, driven only
//! through `akoe-forge` and `akoe` as ephor and programs drive it. Each test
//! plays the example of the FS point it cites. [`mail`] plays the mail points
//! on a synthetic IMAP account. The `sending` files play the send path:
//! [`sending`] is their world, a synthetic IMAP account on the fake network.
//! [`streams`] plays a keeper's streams on a fake WhatsApp account. [`kill`]
//! kills `akoed` at every kill point.

mod kill;
mod mail;
mod sending;
mod sending_five_cases;
mod sending_kill;
mod sending_never;
mod sending_outcomes;
mod sending_programs;
mod sending_refusals;
mod sending_unknown;
mod streams;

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
