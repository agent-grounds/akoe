//! The answer of a method whose path is not built yet: `internal`, a defect
//! in `akoed` (§AR-rpc.3), so a client exits non-zero rather than print a
//! guess.

use akoe_rpc::RpcError;

/// The `internal` error of a method not built yet.
pub fn not_built() -> RpcError {
    RpcError::internal("not built yet")
}
