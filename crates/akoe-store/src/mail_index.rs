//! The mail index, a cache table: one row per message the mail reader listed,
//! with the headers threading, the scope's filter and a reply read
//! (§AR-store.4, §AR-networks.4); and beside it `mail_gone`, the recorded
//! messages known gone from every declared folder, which a reply never
//! answers, and `mail_dropped`, the messages whose rows a read dropped and no
//! read that finished has settled yet. A read that finished listing every
//! declared folder also marks the recorded messages no search finds that no
//! row there locates, which it finds with one query on the partial index
//! `observed_unsearchable` (§AR-store.4.1).
//!
//! Deleting it changes no answer but the store's size, which the quota
//! counts (§AR-store.5.1), and a reply refused while its newest message is a
//! deleted mail no read can judge (§AR-networks.4), and otherwise only the
//! cost of the next read; no purge deletes it. The ids a
//! row's `References` and `In-Reply-To` name are indexed beside it, so a read
//! finds the rows that name a message. The people the owner has written to
//! are derived, never stored: the To, Cc and Bcc of every message in Sent, and
//! the recipients of every accepted operation, read from its frozen bytes.
//! Like every address in the store, none reaches a log (§FS-privacy.2.3).

use std::collections::BTreeSet;

use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};
use akoe_model::{NativeId, Timestamp};
use rusqlite::{OptionalExtension, Row, ToSql, params};

use crate::codec::{J, S, T, ot, u32_of};
use crate::error::Result;
use crate::store::Tx;

const COLUMNS: &str = "folder, uidvalidity, uid, message_id, refs, in_reply_to, subject,
    from_addrs, reply_to, to_addrs, cc_addrs, bcc_addrs, date, internal_date, size, flags,
    bulk, list_post";

/// The native ids no mail server search can name (§AR-networks.4.1), as
/// `observed_unsearchable`'s `WHERE` spells them: a digest, or an id whose
/// UTF-8 holds more bytes than characters, so one past 7-bit, which is
/// [`akoe_model::mail::searchable`] refusing it. A query uses that index only
/// where its `WHERE` holds this same expression (§AR-store.4.1).
pub(crate) const UNSEARCHABLE: &str = "(native_id GLOB 'akoe-digest:*' \
    OR length(CAST(native_id AS BLOB)) != length(native_id))";

/// The sweep's query over `folders` declared folders, bound as `?1`…, and,
/// where `since`, the first time it judges, bound after them: the recorded ids
/// no search can name that no row in a declared folder locates and no mark
/// says gone. Where `since`, a message is judged only where its copy the
/// record read was received and its `Date` written at or after it, and a mail
/// with no `Date`, whose `sent_at` the record took from that copy's
/// `received_at`, is never judged: a copy elsewhere may have reached the
/// server before the days the listing covers (§AR-networks.4). It walks
/// `observed_unsearchable` and looks each id up by key in `mail_gone` and by
/// `mail_index_message_id` in the index (§AR-store.4.1).
pub(crate) fn unlocated_sql(folders: usize, since: bool) -> String {
    let declared: Vec<String> = (1..=folders).map(|i| format!("?{i}")).collect();
    let declared = declared.join(", ");
    let from = if since {
        let at = folders + 1;
        format!(" AND received_at >= ?{at} AND sent_at >= ?{at} AND sent_at <> received_at")
    } else {
        String::new()
    };
    format!(
        "SELECT native_id FROM observed
         WHERE {UNSEARCHABLE}{from}
             AND NOT EXISTS (SELECT 1 FROM mail_gone g WHERE g.native_id = observed.native_id)
             AND NOT EXISTS (SELECT 1 FROM mail_index m
                 WHERE m.message_id = observed.native_id AND m.folder IN ({declared}))"
    )
}

fn row(r: &Row<'_>) -> rusqlite::Result<MailIndexRow> {
    Ok(MailIndexRow {
        location: MailLocation {
            folder: r.get(0)?,
            uidvalidity: u32_of(r.get(1)?),
            uid: u32_of(r.get(2)?),
        },
        headers: MailHeaders {
            message_id: r.get::<_, Option<S<NativeId>>>(3)?.map(|s| s.0),
            references: r.get::<_, J<Vec<NativeId>>>(4)?.0,
            in_reply_to: r.get::<_, J<Vec<NativeId>>>(5)?.0,
            subject: r.get(6)?,
            from: r.get::<_, J<Vec<String>>>(7)?.0,
            reply_to: r.get::<_, J<Vec<String>>>(8)?.0,
            to: r.get::<_, J<Vec<String>>>(9)?.0,
            cc: r.get::<_, J<Vec<String>>>(10)?.0,
        },
        bcc: r.get::<_, J<Vec<String>>>(11)?.0,
        date: r.get::<_, Option<T>>(12)?.map(|t| t.0),
        internal_date: r.get::<_, T>(13)?.0,
        size: u32_of(r.get(14)?),
        flags: r.get::<_, J<Vec<String>>>(15)?.0,
        bulk: r.get(16)?,
        list_post: r.get(17)?,
    })
}

impl Tx<'_> {
    /// The rows of `folder` under `uidvalidity`, by UID.
    pub fn mail_rows(&self, folder: &str, uidvalidity: u32) -> Result<Vec<MailIndexRow>> {
        self.mail_rows_where(
            "folder = ?1 AND uidvalidity = ?2 ORDER BY uid",
            params![folder, uidvalidity],
        )
    }

    /// The rows, in any folder, of the message `id`.
    pub fn mail_rows_of(&self, id: &NativeId) -> Result<Vec<MailIndexRow>> {
        self.mail_rows_where(
            "message_id = ?1 ORDER BY folder, uidvalidity, uid",
            params![S(id)],
        )
    }

    /// The rows whose `References` or `In-Reply-To` names `id`.
    pub fn mail_rows_naming(&self, id: &NativeId) -> Result<Vec<MailIndexRow>> {
        self.mail_rows_where(
            "(folder, uidvalidity, uid) IN
                 (SELECT folder, uidvalidity, uid FROM mail_index_name WHERE native = ?1)
             ORDER BY folder, uidvalidity, uid",
            params![S(id)],
        )
    }

    /// Adds the row at its location, or replaces the one there. A message
    /// with a row is on the server, so it is no longer known gone.
    pub fn put_mail_row(&self, m: &MailIndexRow) -> Result<()> {
        self.delete_mail_row(&m.location)?;
        let h = &m.headers;
        if let Some(id) = &h.message_id {
            self.conn()
                .execute("DELETE FROM mail_gone WHERE native_id = ?1", params![S(id)])?;
        }
        self.conn().execute(
            &format!(
                "INSERT INTO mail_index ({COLUMNS}) VALUES
                      (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                       ?17, ?18)"
            ),
            params![
                m.location.folder,
                m.location.uidvalidity,
                m.location.uid,
                h.message_id.as_ref().map(S),
                J(&h.references),
                J(&h.in_reply_to),
                h.subject,
                J(&h.from),
                J(&h.reply_to),
                J(&h.to),
                J(&h.cc),
                J(&m.bcc),
                ot(m.date),
                T(m.internal_date),
                m.size,
                J(&m.flags),
                m.bulk,
                m.list_post,
            ],
        )?;
        let named: BTreeSet<&NativeId> = h.references.iter().chain(&h.in_reply_to).collect();
        for id in named {
            self.conn().execute(
                "INSERT INTO mail_index_name (folder, uidvalidity, uid, native)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    m.location.folder,
                    m.location.uidvalidity,
                    m.location.uid,
                    S(id)
                ],
            )?;
        }
        Ok(())
    }

    /// Drops the row of a message gone from its folder, and keeps the
    /// message's id among those dropped, in the same write (§AR-networks.4).
    /// It marks nothing gone, even where no row of the message is left: a
    /// read drops a row before it lists the folder the message may have moved
    /// to, and may not get there. The id stays dropped until a read that
    /// finished settles it, so a read that does not loses no mark: once the
    /// row is gone, no later read could drop it again.
    pub fn drop_mail_row(&self, at: &MailLocation) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO mail_dropped (native_id)
             SELECT message_id FROM mail_index
             WHERE folder = ?1 AND uidvalidity = ?2 AND uid = ?3
                 AND message_id IS NOT NULL",
            params![at.folder, at.uidvalidity, at.uid],
        )?;
        self.delete_mail_row(at)
    }

    /// The messages whose rows a read dropped and that no mark has settled
    /// since, which the next read that finishes marks (§AR-networks.4).
    pub fn mail_dropped(&self) -> Result<BTreeSet<NativeId>> {
        let mut st = self
            .conn()
            .prepare_cached("SELECT native_id FROM mail_dropped ORDER BY native_id")?;
        let ids = st
            .query_map([], |r| r.get::<_, S<NativeId>>(0).map(|s| s.0))?
            .collect::<rusqlite::Result<BTreeSet<_>>>()?;
        Ok(ids)
    }

    /// The recorded messages whose ids no server search can name, received
    /// and dated by their `Date` at or after `since`, a mail with no `Date`
    /// never, or any where it is `None`, that no row in a
    /// folder of `declared` locates and no mark says gone: those a read that
    /// finished listing every declared folder marks gone, also after the
    /// cache was deleted and forgot their drops (§AR-networks.4). One query,
    /// whose cost follows those ids alone, never the size of the record
    /// (§AR-store.4.1).
    pub fn mail_unlocated(
        &self,
        declared: &[&str],
        since: Option<Timestamp>,
    ) -> Result<BTreeSet<NativeId>> {
        let sql = unlocated_sql(declared.len(), since.is_some());
        let mut st = self.conn().prepare_cached(&sql)?;
        let since = since.map(T);
        let mut args: Vec<&dyn ToSql> = declared.iter().map(|f| f as &dyn ToSql).collect();
        if let Some(t) = &since {
            args.push(t);
        }
        let ids = st
            .query_map(args.as_slice(), |r| r.get::<_, S<NativeId>>(0).map(|s| s.0))?
            .collect::<rusqlite::Result<BTreeSet<_>>>()?;
        Ok(ids)
    }

    /// Marks `id` gone from every declared folder, `declared`, the folders the
    /// account's reads list, where a read that finished dropped its last row
    /// in them, or listed them all and found no row of an id no search names,
    /// or a reply's header search that finished found it in none.
    /// Its rows in any other folder are dropped first: no read lists that
    /// folder or drops them, and no copy there speaks (§AR-networks.4.1), so
    /// they neither keep it from being gone nor outlive the mark, and a read
    /// of the folder declared again fetches the message afresh and unmarks it.
    /// Only a recorded message with no row left is marked, so the table holds
    /// only what a reply could answer (§AR-networks.4). Marked or not, `id`
    /// is settled, no longer among those dropped.
    pub fn mark_mail_gone(&self, id: &NativeId, declared: &[&str]) -> Result<()> {
        for row in self.mail_rows_of(id)? {
            if !declared.contains(&row.location.folder.as_str()) {
                self.delete_mail_row(&row.location)?;
            }
        }
        self.conn().execute(
            "INSERT OR IGNORE INTO mail_gone (native_id)
             SELECT ?1 WHERE EXISTS (SELECT 1 FROM observed WHERE native_id = ?1)
                 AND NOT EXISTS (SELECT 1 FROM mail_index WHERE message_id = ?1)",
            params![S(id)],
        )?;
        self.conn().execute(
            "DELETE FROM mail_dropped WHERE native_id = ?1",
            params![S(id)],
        )?;
        Ok(())
    }

    /// Whether `id` is known gone from every declared folder (§AR-networks.4).
    pub fn mail_gone(&self, id: &NativeId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM mail_gone WHERE native_id = ?1",
                params![S(id)],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    fn delete_mail_row(&self, at: &MailLocation) -> Result<()> {
        self.conn().execute(
            "DELETE FROM mail_index WHERE folder = ?1 AND uidvalidity = ?2 AND uid = ?3",
            params![at.folder, at.uidvalidity, at.uid],
        )?;
        Ok(())
    }

    /// Drops every row of `folder` held under another UIDVALIDITY; the
    /// messages are not gone, only renumbered, so none is marked gone.
    pub fn drop_stale_mail_rows(&self, folder: &str, uidvalidity: u32) -> Result<()> {
        self.conn().execute(
            "DELETE FROM mail_index WHERE folder = ?1 AND uidvalidity != ?2",
            params![folder, uidvalidity],
        )?;
        Ok(())
    }

    /// The addresses the owner has written to, lower case: the To, Cc and Bcc
    /// of every message in `sent`, whatever its date, and the recipients of
    /// every operation recorded `accepted`, read from its frozen bytes
    /// (§AR-store.4, §FS-record.7.2). A failed or refused attempt adds no one.
    pub fn written_to(&self, sent: Option<&str>) -> Result<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        if let Some(sent) = sent {
            let mut st = self.conn().prepare_cached(
                "SELECT to_addrs, cc_addrs, bcc_addrs FROM mail_index WHERE folder = ?1",
            )?;
            let rows = st.query_map([sent], |r| {
                Ok((
                    r.get::<_, J<Vec<String>>>(0)?.0,
                    r.get::<_, J<Vec<String>>>(1)?.0,
                    r.get::<_, J<Vec<String>>>(2)?.0,
                ))
            })?;
            for r in rows {
                let (to, cc, bcc) = r?;
                out.extend(
                    to.into_iter()
                        .chain(cc)
                        .chain(bcc)
                        .map(|a| a.to_lowercase()),
                );
            }
        }
        let mut st = self.conn().prepare_cached(
            "SELECT frozen FROM operation WHERE state = 'accepted' AND frozen IS NOT NULL",
        )?;
        let frozen = st.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
        for bytes in frozen {
            out.extend(crate::frozen::recipients(&bytes?));
        }
        Ok(out)
    }

    fn mail_rows_where(
        &self,
        clause: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<MailIndexRow>> {
        let sql = format!("SELECT {COLUMNS} FROM mail_index WHERE {clause}");
        let mut st = self.conn().prepare_cached(&sql)?;
        let rows = st
            .query_map(args, row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Drops the index rows, and what is known gone or dropped, which a test
    /// or a rebuild deletes with the rest of the cache (§AR-store.4).
    pub(crate) fn drop_mail_index(&self) -> Result<()> {
        self.conn().execute("DELETE FROM mail_index", [])?;
        self.conn().execute("DELETE FROM mail_gone", [])?;
        self.conn().execute("DELETE FROM mail_dropped", [])?;
        Ok(())
    }
}
