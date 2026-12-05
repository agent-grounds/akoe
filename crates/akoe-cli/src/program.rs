//! The four commands for programs: send, read a conversation, an operation's
//! status, and wait for something new (§FS-interfaces.4).
//!
//! Each prints its answer as one JSON line on stdout and exits by the answer:
//! `akoe send` 0, 3 or 6 by its outcome, `akoe operation` by the recorded
//! outcome and finding, and `akoe wait` 0 or 75 (§AR-rpc.3). An `unknown` is
//! an answer, printed on stdout with exit 6, so a program that reads only the
//! exit code never takes it for success.

use std::fs;

use akoe_model::{AccountName, CallerKey, ConversationId, OperationNumber};
use akoe_rpc::request::{OperationRef, OperationRequest, SendRequest, ThreadRequest, WaitRequest};
use akoe_rpc::views::Cursor;

use crate::Run;
use crate::args::SendArgs;
use crate::report::{Style, Who};

/// `akoe send` (§FS-interfaces.4.1): the recipients, subject, label and body
/// go to `akoed` as the payload it freezes, and a descriptor as it stands.
pub fn send(run: &mut Run<'_, '_>, a: SendArgs) -> u8 {
    let body = match fs::read_to_string(&a.body_file) {
        Ok(body) => body,
        Err(e) => {
            let line = format!("akoe: cannot read {}: {e}", a.body_file.display());
            return run.usage_error(&line);
        }
    };
    let reply_to = match a.reply_to.as_deref().map(serde_json::from_str) {
        None => None,
        Some(Ok(descriptor)) => Some(descriptor),
        Some(Err(e)) => {
            return run.usage_error(&format!("akoe: --reply-to is not a descriptor: {e}"));
        }
    };
    let who = Who::Account(a.account.clone());
    let call = SendRequest {
        account: a.account,
        as_project: a.as_project,
        key: a.key,
        to: a.to,
        cc: a.cc,
        subject: a.subject,
        label: a.label,
        body,
        reply_to,
    };
    run.render(&who, call, Style::Line, |answer| answer.exit_code())
}

/// `akoe thread` (§FS-interfaces.4.2).
pub fn thread(run: &mut Run<'_, '_>, account: AccountName, conversation: ConversationId) -> u8 {
    let who = Who::Account(account.clone());
    let call = ThreadRequest {
        account,
        conversation,
    };
    run.render(&who, call, Style::Line, |_| akoe_rpc::exit::OK)
}

/// `akoe operation` (§FS-interfaces.4.3), by key or by number; clap holds
/// that exactly one is given.
pub fn operation(
    run: &mut Run<'_, '_>,
    account: AccountName,
    key: Option<CallerKey>,
    number: Option<OperationNumber>,
) -> u8 {
    let which = match (key, number) {
        (Some(key), _) => OperationRef::Key(key),
        (None, Some(number)) => OperationRef::Number(number),
        (None, None) => return run.usage_error("akoe: operation takes --key or a number"),
    };
    let who = Who::Account(account.clone());
    let call = OperationRequest { account, which };
    run.render(&who, call, Style::Line, |answer| answer.exit_code())
}

/// `akoe wait` (§FS-interfaces.4.4): the cursor goes back opaque, and the new
/// one is printed whether or not anything moved.
pub fn wait(run: &mut Run<'_, '_>, account: AccountName, after: String) -> u8 {
    let who = Who::Account(account.clone());
    let call = WaitRequest {
        account,
        after: Cursor(after),
    };
    run.render(&who, call, Style::Line, |answer| answer.exit_code())
}
