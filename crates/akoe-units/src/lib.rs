//! The cutter: which episode or exchange a stream message joins, and when a
//! unit closes (§AR-crates.1, §FS-names.1.5, §FS-names.1.6). A stub: the rules
//! land with step 2 of §AR-crates.2.
//!
//! Pure rules with the time passed in and no I/O. The account's actor hands the
//! cutter a stream's records, the time, how far the account vouches and the
//! scope's start date, and commits the membership it returns with the record
//! (§AR-store.2.1). It gives no unit to a message dated before the start date,
//! nor to a channel message the reader marked as a native thread's root or
//! broadcast reply (`akoe_model::message::ThreadMark`), and it reads a message's
//! addressing against the owner's identities, never its words
//! (`akoe_model::message::Addressing::addresses`). Its fake-clock fixtures play
//! §AR-testing.2.
