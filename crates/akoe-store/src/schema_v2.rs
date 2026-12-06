//! Version 2 of the schema adds one cache table of §AR-store.4, `mail_gone`:
//! the recorded mail messages known gone from every declared folder, which a
//! reply never answers (§AR-networks.4).

/// The SQL that takes a version-1 store to version 2.
pub(crate) const V2: &str = r#"
CREATE TABLE mail_gone (
    native_id TEXT PRIMARY KEY
) WITHOUT ROWID;
"#;
