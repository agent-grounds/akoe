//! `settle`: `{}` once the network took the move, and otherwise a non-zero
//! exit with one line on stderr, as ephor's settle contract asks, unlike a
//! reply's typed `refused` (§AR-forge.6, §FS-interfaces.3.3).
//!
//! `akoed`'s `refused` prints `<account>: refused: settle: <why>` and its
//! `failed` prints `<account>: settle failed: <why>`, both exiting 1; every
//! other error is a failure like any other (§AR-forge.1). It never prints a
//! `status` envelope, because ephor's settle answer is an empty object.

use akoe_model::AccountName;
use akoe_model::diagnosis::{settle_failed_line, settle_refused_line};
use akoe_rpc::views::Done;
use akoe_rpc::{ClientError, ErrorCode, exit};

use crate::failure::Failure;

/// What a settle prints, or the failure it is.
pub fn answer(account: &AccountName, result: Result<Done, ClientError>) -> Result<Done, Failure> {
    match result {
        Ok(done) => Ok(done),
        Err(ClientError::Rpc(e)) if e.code == ErrorCode::Refused => Err(Failure {
            line: settle_refused_line(account, &e.message),
            code: exit::FORGE_FAILURE,
        }),
        Err(ClientError::Rpc(e)) if e.code == ErrorCode::Failed => Err(Failure {
            line: settle_failed_line(account, &e.message),
            code: exit::FORGE_FAILURE,
        }),
        Err(e) => Err(Failure::from_client(account, &e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::diagnosis::SettleRefusal;
    use akoe_rpc::RpcError;

    #[test]
    fn a_chat_is_refused_and_a_cut_off_move_failed() {
        // §AR-forge.6's example on wa-me.
        let wa_me: AccountName = "wa-me".parse().unwrap();
        let refused = RpcError::settle_refused(&SettleRefusal::Stream);
        let f = answer(&wa_me, Err(ClientError::Rpc(refused))).unwrap_err();
        assert_eq!(f.line, "wa-me: refused: settle: a chat is never archived");
        assert_eq!(f.code, 1);
        let failed = RpcError::settle_failed("the move's answer was lost");
        let f = answer(&wa_me, Err(ClientError::Rpc(failed))).unwrap_err();
        assert_eq!(f.line, "wa-me: settle failed: the move's answer was lost");
        assert_eq!(f.code, 1);
        assert_eq!(answer(&wa_me, Ok(Done {})), Ok(Done {}));
    }
}
