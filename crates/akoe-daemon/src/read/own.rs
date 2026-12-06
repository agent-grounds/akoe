//! Akoe's own mail as a read finds it: whichever copy speaks for it, its Sent
//! copy or a list's that rewrote its `From` while the Sent filing is owed, it
//! is recorded as the account's address wrote it and shown from its frozen
//! bytes, so it reads the same before any copy is read and after
//! (§AR-networks.4.1, §AR-forge.2.1).

use akoe_model::message::ObservedMessage;
use akoe_model::{ConversationKey, OperationNumber};
use akoe_net_mail::ReadBack;
use akoe_rpc::RpcError;
use akoe_store::Tx;

use super::failed;
use super::record::Recording;

/// Akoe's own mail, which `m` is when its `Message-ID` is an operation's of
/// its conversation: as the account's address wrote it, at the `Date` it was
/// rendered with, whichever copy the read reported; none for any other
/// message, and for one the owner's identities wrote.
pub(super) fn recorded(
    store: &Tx<'_>,
    how: &Recording<'_>,
    key: ConversationKey,
    m: &ObservedMessage,
) -> Result<Option<ObservedMessage>, RpcError> {
    let address = how.account.mail.as_ref().map(|a| a.address.parse());
    let Some(Ok(address)) = address.filter(|_| !how.mine(&m.author)) else {
        return Ok(None);
    };
    let Some(op) = store.correlated(key, &m.native_id).map_err(failed)? else {
        return Ok(None);
    };
    Ok(Some(ObservedMessage {
        author: address,
        author_name: None,
        sent_at: read_back(store, op)?.map_or(m.sent_at, |b| b.when),
        ..m.clone()
    }))
}

/// What a read reports of Akoe's own mail, operation `op`, from its frozen
/// bytes; none once a purge took them, when the copy found speaks for it
/// (§AR-store.5).
pub(super) fn read_back(tx: &Tx<'_>, op: OperationNumber) -> Result<Option<ReadBack>, RpcError> {
    let frozen = tx.operation(op).map_err(failed)?.and_then(|o| o.frozen);
    Ok(frozen.as_deref().and_then(akoe_net_mail::read_back))
}
