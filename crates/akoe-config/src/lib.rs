//! Akoe's configuration files, their validation, the source blocks and the
//! printer's other proposals (§AR-crates.1, §AR-forge.5, §FS-interfaces.2.3).
//!
//! The configuration lives under Akoe's own user's `~/.config/akoe`
//! (§FS-privacy.2.1, [`Layout`]): `akoe.toml` lists the accounts in order, the
//! owner's identities and `report_from`, and each `<account>.toml` declares one
//! account, its ownership, senders, `replies`, quota, mail settings and scopes
//! (§FS-interfaces.2.2, §FS-sending.8, §FS-record.4.3, §FS-record.7).
//! [`Config::load`] reads them all, refuses with every problem it finds, each
//! naming its file, line and key and never quoting a value
//! (§FS-privacy.2.3), and builds each source's `akoe_model::Scope`.
//!
//! [`Config::proposal`] is what `akoe config sources` prints but the rooms
//! seen: the status.json blocks, byte-identical across unrelated changes, the
//! private sources, the fallback claims and `me`'s status provider. It reads
//! no store: `akoed` adds the rooms seen (§AR-crates.1). Which adapter serves
//! an account is the daemon's choice, by the account's network.

pub mod account;
pub mod activation;
mod chat;
pub mod config;
pub mod error;
pub mod fixture;
pub mod layout;
pub mod mail;
mod main_file;
pub mod printer;
pub mod quota;
pub mod render;
mod rules;
pub mod scopes;
mod tree;
mod version;

pub use account::{Account, Ownership};
pub use config::Config;
pub use error::{ConfigError, KeyPath, Problem};
pub use layout::Layout;
pub use mail::{MailAuth, MailServer, MailSettings, Tls};
pub use main_file::DEFAULT_FORGE;
pub use printer::{Home, Proposal, SourceBlock, StatusProvider, rooms_seen};
pub use quota::{Quota, QuotaLevel};
pub use rules::network_timeout_seconds;
pub use scopes::{Source, VenueRef};
