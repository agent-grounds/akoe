//! The mail index, a cache table: one row per message the mail reader listed,
//! with the headers threading, the scope's filter and a reply read
//! (§AR-store.4, §AR-networks.4).
//!
//! Deleting it changes no answer, only the cost of the next read. The ids a
//! row's `References` and `In-Reply-To` name are indexed beside it, so a read
//! finds the rows that name a message. The people the owner has written to
//! are derived, never stored: the To, Cc and Bcc of every message in Sent, and
//! the recipients of every accepted operation, read from its frozen bytes.
//! Like every address in the store, none reaches a log (§FS-privacy.2.3).

use std::collections::BTreeSet;

use akoe_model::NativeId;
use akoe_model::mail::{MailHeaders, MailIndexRow, MailLocation};
use rusqlite::{Row, params};

use crate::codec::{J, S, T, ot, u32_of};
use crate::error::Result;
use crate::store::Tx;

const COLUMNS: &str = "folder, uidvalidity, uid, message_id, refs, in_reply_to, subject,
    from_addrs, reply_to, to_addrs, cc_addrs, bcc_addrs, date, internal_date, size, flags,
    bulk, list_post";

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

    /// Adds the row at its location, or replaces the one there.
    pub fn put_mail_row(&self, m: &MailIndexRow) -> Result<()> {
        self.drop_mail_row(&m.location)?;
        let h = &m.headers;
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

    /// Drops the row of a message gone from its folder (§AR-networks.4).
    pub fn drop_mail_row(&self, at: &MailLocation) -> Result<()> {
        self.conn().execute(
            "DELETE FROM mail_index WHERE folder = ?1 AND uidvalidity = ?2 AND uid = ?3",
            params![at.folder, at.uidvalidity, at.uid],
        )?;
        Ok(())
    }

    /// Drops every row of `folder` held under another UIDVALIDITY.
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

    /// Drops the index rows a test or a rebuild deletes with the rest of the
    /// cache (§AR-store.4).
    pub(crate) fn drop_mail_index(&self) -> Result<()> {
        self.conn().execute("DELETE FROM mail_index", [])?;
        Ok(())
    }
}
