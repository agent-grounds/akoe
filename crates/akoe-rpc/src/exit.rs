//! The exit codes of Akoe's clients (§FS-interfaces.4, §AR-rpc.3, §AR-forge.1).
//!
//! `akoe`'s codes are fixed, so a program that reads only the exit code never
//! takes an `unknown` for success. `akoe-forge` exits 0 for every reply answer,
//! 1 for a failure line ephor reads, 64 for a subcommand it does not take, 69
//! when `akoed` cannot be reached and 70 for a defect.

/// Done; for a send, `accepted`.
pub const OK: u8 = 0;
/// `akoe-forge`: a failure, with one line on stderr starting with the account.
pub const FORGE_FAILURE: u8 = 1;
/// Refused; nothing was admitted.
pub const REFUSED: u8 = 2;
/// `rejected`; from `akoe operation`, also an `unknown` found `not-sent`.
pub const REJECTED: u8 = 3;
/// The account cannot vouch now.
pub const CANNOT_VOUCH: u8 = 4;
/// No such account, conversation or operation.
pub const NOT_FOUND: u8 = 5;
/// `unknown`.
pub const UNKNOWN: u8 = 6;
/// A usage error: `akoe-forge` given a subcommand it does not take.
pub const USAGE: u8 = 64;
/// Akoe is not running, or cannot be reached from here.
pub const UNREACHABLE: u8 = 69;
/// A defect in `akoed`.
pub const INTERNAL: u8 = 70;
/// `akoe wait`: nothing new.
pub const NOTHING_NEW: u8 = 75;
/// The socket does not grant the method.
pub const WRONG_SOCKET: u8 = 77;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_are_distinct() {
        let all = [
            OK,
            FORGE_FAILURE,
            REFUSED,
            REJECTED,
            CANNOT_VOUCH,
            NOT_FOUND,
            UNKNOWN,
            USAGE,
            UNREACHABLE,
            INTERNAL,
            NOTHING_NEW,
            WRONG_SOCKET,
        ];
        let mut sorted = all.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), all.len());
    }
}
