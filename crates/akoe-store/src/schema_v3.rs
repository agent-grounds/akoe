//! Version 3 of the schema adds one cache table of §AR-store.4,
//! `mail_dropped`: the ids of the mail messages whose index rows a read
//! dropped, kept until a read that finished marks them gone or finds a row of
//! them held, so a read that does not finish loses no mark (§AR-networks.4).

/// The SQL that takes a version-2 store to version 3.
pub(crate) const V3: &str = r#"
CREATE TABLE mail_dropped (
    native_id TEXT PRIMARY KEY
) WITHOUT ROWID;
"#;
