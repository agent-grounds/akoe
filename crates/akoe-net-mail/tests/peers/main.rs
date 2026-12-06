//! The mail adapter against `akoe-testkit`'s scripted IMAP and SMTP peers:
//! the reader, the sender and its follow-ups, settle, and the mail-specific
//! conformance assertions, each checked by the commands the peers logged
//! (§AR-testing.3, §AR-networks.4).

mod addresses;
mod common;
mod conformance;
mod copies;
mod cost;
mod eight_bit;
mod follow_up;
mod gone;
mod kit;
mod reader;
mod record;
mod refusals;
mod sender;
mod settle;
mod sweep;
