//! The end-to-end suite: the built `akoed` on fake accounts, driven only
//! through `akoe-forge` and `akoe` as ephor and programs drive it. Each test
//! plays the example of the FS point it cites. The frame holds one test; the
//! suite lands with the daemon.

use akoe_rpc::exit;

mod streams;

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
