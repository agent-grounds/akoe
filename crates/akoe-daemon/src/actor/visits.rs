//! The visit notes, a test's view of an actor's inbox: a `fault-injection`
//! build run with `AKOE_NOTE_VISITS=1` logs `visit queued account=<account>
//! method=<method>` once a visit is in its account's inbox, behind whatever
//! the actor is running, so a test waits for a request to wait behind a visit
//! it holds rather than sleep and hope (§AR-testing.5.1). The method is the
//! one of the request the visit serves; a visit no request makes, such as the
//! follow-up timer's, names none. A release build writes no such line.

use std::future::Future;

use akoe_model::AccountName;
use akoe_rpc::Method;

/// The variable that turns the notes on, in a `fault-injection` build.
pub const NOTE_ENV: &str = "AKOE_NOTE_VISITS";

#[cfg(feature = "fault-injection")]
tokio::task_local! {
    /// The method of the request the task serves.
    static SERVING: Method;
}

/// Runs `request`, the answering of one request for `method`, so each visit
/// it makes is noted with its method.
#[cfg(feature = "fault-injection")]
pub async fn serving<F: Future>(method: Method, request: F) -> F::Output {
    SERVING.scope(method, request).await
}

/// Runs `request`; a release build notes nothing.
#[cfg(not(feature = "fault-injection"))]
pub async fn serving<F: Future>(_method: Method, request: F) -> F::Output {
    request.await
}

/// A visit to `account` is in its inbox: noted when [`NOTE_ENV`] is `1`.
#[cfg(feature = "fault-injection")]
pub(super) fn queued(account: &AccountName) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os(NOTE_ENV).is_some_and(|v| v == "1")) {
        return;
    }
    let line = crate::log::Line::new("visit queued").account(account);
    match served() {
        Some(method) => line.method(method).info(),
        None => line.info(),
    }
}

/// The method of the request the task serves, if it serves one.
#[cfg(feature = "fault-injection")]
fn served() -> Option<Method> {
    SERVING.try_with(|m| *m).ok()
}

/// A release build notes nothing.
#[cfg(not(feature = "fault-injection"))]
pub(super) fn queued(_account: &AccountName) {}

#[cfg(all(test, feature = "fault-injection"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_visit_names_the_method_of_the_request_it_serves_and_no_other() {
        // §AR-testing.5.1: a request's visits name its method; a visit no request makes, none.
        let inside = serving(Method::Status, async { served() }).await;
        assert_eq!(inside, Some(Method::Status));
        assert_eq!(served(), None);
    }
}
