//! `akoed`'s log: lines to stderr, which the journal keeps, that carry no
//! content (§AR-overview.6, §FS-privacy.2.3).
//!
//! A line names an account, a source, an internal conversation key, an
//! operation number, a count, a duration or an outcome, and nothing else; a
//! request's line also names its method, a word of the protocol. The daemon's
//! own lines go through [`Line`], whose fields take only those typed values
//! and words spelled as `&'static str`, so a message's words, a subject, an
//! address, a network id or a token cannot be formatted into one.
//! A diagnosis returned to the caller may quote content; it is never logged.
//!
//! **Example.** `Line::new("refused").account(&name).conv(key).outcome("stale")`
//! writes `refused account=mail-me conv=17 outcome=stale`.

use std::fmt;
use std::time::Duration;

use akoe_model::{AccountName, ConversationKey, OperationNumber, ProviderName};
use akoe_rpc::Method;

/// The environment variable holding the log filter, `info` by default.
pub const LOG_ENV: &str = "AKOE_LOG";

/// Starts the log: plain lines to stderr, filtered by [`LOG_ENV`], and only
/// Akoe's own ([`own`]). A second call does nothing.
pub fn init() {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    let filter = tracing_subscriber::EnvFilter::try_from_env(LOG_ENV)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_target(false)
        .finish()
        .with(tracing_subscriber::filter::filter_fn(|m| own(m.target())))
        .try_init();
}

/// Whether a line's target is one of Akoe's own crates. A library's line
/// can quote what it carried, as an IMAP library's trace quotes a whole
/// message, so none is written, whatever [`LOG_ENV`] asks (§FS-privacy.2.3).
pub fn own(target: &str) -> bool {
    let krate = target.split("::").next().unwrap_or(target);
    krate == "akoed" || krate == "akoe" || krate.starts_with("akoe_")
}

/// One field of a log line; the only values a line can carry.
#[derive(Debug, Clone)]
enum Field {
    Method(Method),
    Account(AccountName),
    Source(ProviderName),
    Conv(ConversationKey),
    Op(OperationNumber),
    Count(&'static str, u64),
    Duration(Duration),
    Outcome(&'static str),
}

/// A content-free log line, built field by field and written once
/// (§FS-privacy.2.3).
#[derive(Debug, Clone)]
#[must_use = "a line is written by info, warn or error"]
pub struct Line {
    what: &'static str,
    fields: Vec<Field>,
}

impl Line {
    /// A line about `what`, such as `recovered` or `request`.
    pub fn new(what: &'static str) -> Self {
        Self {
            what,
            fields: Vec::new(),
        }
    }

    /// The protocol method a request named.
    pub fn method(mut self, method: Method) -> Self {
        self.fields.push(Field::Method(method));
        self
    }

    /// The account.
    pub fn account(mut self, account: &AccountName) -> Self {
        self.fields.push(Field::Account(account.clone()));
        self
    }

    /// The source, by its provider name.
    pub fn source(mut self, source: &ProviderName) -> Self {
        self.fields.push(Field::Source(source.clone()));
        self
    }

    /// The internal conversation key, an integer.
    pub fn conv(mut self, key: ConversationKey) -> Self {
        self.fields.push(Field::Conv(key));
        self
    }

    /// The operation number.
    pub fn op(mut self, number: OperationNumber) -> Self {
        self.fields.push(Field::Op(number));
        self
    }

    /// A count, named by a fixed word such as `unknown` or `units`.
    pub fn count(mut self, name: &'static str, n: u64) -> Self {
        self.fields.push(Field::Count(name, n));
        self
    }

    /// A duration.
    pub fn duration(mut self, d: Duration) -> Self {
        self.fields.push(Field::Duration(d));
        self
    }

    /// An outcome, spelled by a fixed word such as `accepted` or `stale`.
    pub fn outcome(mut self, outcome: &'static str) -> Self {
        self.fields.push(Field::Outcome(outcome));
        self
    }

    /// Writes the line at info.
    pub fn info(self) {
        tracing::info!("{self}");
    }

    /// Writes the line at warn.
    pub fn warn(self) {
        tracing::warn!("{self}");
    }

    /// Writes the line at error.
    pub fn error(self) {
        tracing::error!("{self}");
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.what)?;
        for field in &self.fields {
            match field {
                Field::Method(m) => write!(f, " method={m}")?,
                Field::Account(a) => write!(f, " account={a}")?,
                Field::Source(s) => write!(f, " source={s}")?,
                Field::Conv(k) => write!(f, " conv={}", k.get())?,
                Field::Op(n) => write!(f, " op={}", n.get())?,
                Field::Count(name, n) => write!(f, " {name}={n}")?,
                Field::Duration(d) => write!(f, " ms={}", d.as_millis())?,
                Field::Outcome(o) => write!(f, " outcome={o}")?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_holds_names_keys_numbers_and_outcomes_alone() {
        // §FS-privacy.2.3's example: the journal records the account, the key and the outcome.
        let line = Line::new("refused")
            .account(&"mail-me".parse().unwrap())
            .conv(ConversationKey(17))
            .outcome("stale");
        assert_eq!(
            line.to_string(),
            "refused account=mail-me conv=17 outcome=stale"
        );
        let line = Line::new("recovered")
            .account(&"wa-me".parse().unwrap())
            .op(OperationNumber(12))
            .count("unknown", 1)
            .duration(Duration::from_millis(3));
        assert_eq!(
            line.to_string(),
            "recovered account=wa-me op=12 unknown=1 ms=3"
        );
    }

    #[test]
    fn only_akoe_s_own_crates_reach_the_log() {
        // §FS-privacy.2.3.2: a library's trace may quote a message; it is never written.
        for target in [
            "akoe_daemon::log",
            "akoe_store::unit",
            "akoe_net_mail",
            "akoed",
        ] {
            assert!(own(target), "{target}");
        }
        for target in [
            "async_imap::imap_stream",
            "rustls::client",
            "lettre",
            "akoeish",
        ] {
            assert!(!own(target), "{target}");
        }
    }
}
