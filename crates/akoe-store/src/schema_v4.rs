//! Version 4 of the schema adds one index to `observed`:
//! `observed_unsearchable`, a partial index of the messages whose native ids
//! no mail server search can name, a digest or an id past 7-bit, by when the
//! server received each and when its `Date` says it was sent, so a read's
//! sweep of the gone marks is one query whose cost follows those ids alone
//! (§AR-store.4.1, §AR-networks.4). It adds an index and no row, so it
//! changes nothing the record holds.

/// The SQL that takes a version-3 store to version 4. Its `WHERE` is the
/// expression of [`crate::mail_index::UNSEARCHABLE`], which a query must hold
/// to use the index.
pub(crate) const V4: &str = r#"
CREATE INDEX observed_unsearchable ON observed(received_at, sent_at, native_id)
    WHERE (native_id GLOB 'akoe-digest:*'
        OR length(CAST(native_id AS BLOB)) != length(native_id));
"#;
