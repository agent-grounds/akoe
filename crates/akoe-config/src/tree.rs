//! A walk over one parsed TOML file that keeps every key's place, so each
//! problem names the file, line, column and key (§FS-interfaces.7), and none
//! quotes a value (§FS-privacy.2.3).
//!
//! The walk collects problems rather than stopping at the first, and a table
//! reports every key nobody asked for, so a misspelt key is refused rather
//! than silently ignored: no choice takes effect that the person did not make
//! as they meant it (§FS-record.7). A secret written into a file is refused by
//! name, since secrets are typed at `akoe pair` and kept apart (§FS-privacy.1).

use std::ops::Range;
use std::path::Path;
use std::str::FromStr;

use akoe_model::{CalendarDate, ParseError};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::error::{KeyPath, Problem};

/// Keys that would hold a secret, refused wherever they appear (§FS-privacy.1).
const SECRET_KEYS: [&str; 9] = [
    "password",
    "app_password",
    "passphrase",
    "secret",
    "client_secret",
    "token",
    "access_token",
    "refresh_token",
    "api_key",
];

/// One file being read: its text, and the problems found so far.
pub(crate) struct Doc<'s> {
    file: &'s Path,
    text: &'s str,
    pub(crate) problems: Vec<Problem>,
}

impl<'s> Doc<'s> {
    /// A walk over `text`, the contents of `file`.
    pub(crate) fn new(file: &'s Path, text: &'s str) -> Self {
        Self {
            file,
            text,
            problems: Vec::new(),
        }
    }

    /// The problems found, in the order they appear in the file; those with no
    /// place to point at come last.
    pub(crate) fn into_problems(mut self) -> Vec<Problem> {
        self.problems
            .sort_by_key(|p| p.at.unwrap_or((u32::MAX, u32::MAX)));
        self.problems
    }

    /// The file's tables, or `None` with the syntax problem recorded.
    pub(crate) fn parse(&mut self) -> Option<Spanned<DeTable<'s>>> {
        match DeTable::parse(self.text) {
            Ok(t) => Some(t),
            Err(e) => {
                let at = e.span().map(|s| self.line_col(s.start));
                self.problems.push(Problem {
                    file: self.file.to_owned(),
                    at,
                    key: None,
                    why: format!("not valid TOML: {}", e.message()),
                });
                None
            }
        }
    }

    /// Records a problem at `span`, under `key`.
    pub(crate) fn fail(
        &mut self,
        span: Option<Range<usize>>,
        key: &KeyPath,
        why: impl Into<String>,
    ) {
        let at = span.map(|s| self.line_col(s.start));
        self.problems.push(Problem {
            file: self.file.to_owned(),
            at,
            key: Some(key.clone()),
            why: why.into(),
        });
    }

    fn line_col(&self, offset: usize) -> (u32, u32) {
        let before = &self.text[..offset.min(self.text.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        (
            u32::try_from(line).unwrap_or(u32::MAX),
            u32::try_from(column).unwrap_or(u32::MAX),
        )
    }
}

/// A value and its key's path.
#[derive(Clone)]
pub(crate) struct Item<'a, 'i> {
    v: &'a Spanned<DeValue<'i>>,
    pub(crate) path: KeyPath,
}

/// One entry of a table whose keys are the person's own.
pub(crate) struct Entry<'a, 'i> {
    /// The key, which a problem never prints.
    pub(crate) key: &'a str,
    /// Where the key is.
    pub(crate) key_span: Range<usize>,
    /// Its value.
    pub(crate) item: Item<'a, 'i>,
}

/// A table being read: the keys asked for are marked, and [`Table::finish`]
/// refuses the rest.
pub(crate) struct Table<'a, 'i> {
    t: &'a DeTable<'i>,
    span: Range<usize>,
    pub(crate) path: KeyPath,
    used: Vec<&'a str>,
}

impl<'a, 'i> Table<'a, 'i> {
    /// The file's root table.
    pub(crate) fn root(t: &'a Spanned<DeTable<'i>>) -> Self {
        Self {
            t: t.get_ref(),
            span: t.span(),
            path: KeyPath::root(),
            used: Vec::new(),
        }
    }

    /// The value at `key`, marking it read.
    pub(crate) fn take(&mut self, key: &str) -> Option<Item<'a, 'i>> {
        let (k, v) = self.t.iter().find(|(k, _)| k.get_ref().as_ref() == key)?;
        self.used.push(k.get_ref().as_ref());
        Some(Item {
            v,
            path: self.path.key(key),
        })
    }

    /// The value at `key`, or a problem saying it is missing.
    pub(crate) fn require(&mut self, doc: &mut Doc<'_>, key: &str) -> Option<Item<'a, 'i>> {
        let item = self.take(key);
        if item.is_none() {
            let span = (!self.path.is_root()).then(|| self.span.clone());
            doc.fail(span, &self.path.key(key), "missing");
        }
        item
    }

    /// Every entry, for a table whose keys are the person's own, such as rooms;
    /// each value's path shows its key as `<what>`.
    pub(crate) fn entries(&mut self, what: &str) -> Vec<Entry<'a, 'i>> {
        let path = self.path.masked(what);
        self.t
            .iter()
            .map(|(k, v)| {
                self.used.push(k.get_ref().as_ref());
                Entry {
                    key: k.get_ref().as_ref(),
                    key_span: k.span(),
                    item: Item {
                        v,
                        path: path.clone(),
                    },
                }
            })
            .collect()
    }

    /// Refuses every key nobody asked for, by name where the name is a plain
    /// word and as an unknown key otherwise.
    pub(crate) fn finish(self, doc: &mut Doc<'_>) {
        let mut unread: Vec<_> = self
            .t
            .iter()
            .map(|(k, _)| k)
            .filter(|k| !self.used.contains(&k.get_ref().as_ref()))
            .collect();
        unread.sort_by_key(|k| k.span().start);
        for k in unread {
            let name = k.get_ref().as_ref();
            let plain = name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            if SECRET_KEYS.contains(&name) {
                doc.fail(
                    Some(k.span()),
                    &self.path.key(name),
                    "a secret never goes in a configuration file: `akoe pair` asks for it and \
                     keeps it under ~/.secrets/akoe/<account>/",
                );
            } else if plain {
                doc.fail(Some(k.span()), &self.path.key(name), "unknown key");
            } else {
                doc.fail(Some(k.span()), &self.path.masked("key"), "unknown key");
            }
        }
    }
}

impl<'a, 'i> Item<'a, 'i> {
    /// Where the value is in the file.
    pub(crate) fn span(&self) -> Range<usize> {
        self.v.span()
    }

    /// Records a problem with this value.
    pub(crate) fn fail(&self, doc: &mut Doc<'_>, why: impl Into<String>) {
        doc.fail(Some(self.span()), &self.path, why);
    }

    fn wrong(&self, doc: &mut Doc<'_>, want: &str) {
        let found = self.v.get_ref().type_str();
        self.fail(doc, format!("expected {want}, found {found}"));
    }

    /// The value as a string.
    pub(crate) fn str(&self, doc: &mut Doc<'_>) -> Option<&'a str> {
        match self.v.get_ref() {
            DeValue::String(s) => Some(s.as_ref()),
            _ => {
                self.wrong(doc, "a string");
                None
            }
        }
    }

    /// The value as a boolean.
    pub(crate) fn bool(&self, doc: &mut Doc<'_>) -> Option<bool> {
        match self.v.get_ref() {
            DeValue::Boolean(b) => Some(*b),
            _ => {
                self.wrong(doc, "true or false");
                None
            }
        }
    }

    /// The value as a whole number of at least `min`.
    pub(crate) fn uint(&self, doc: &mut Doc<'_>, min: u64) -> Option<u64> {
        let DeValue::Integer(i) = self.v.get_ref() else {
            self.wrong(doc, "a whole number");
            return None;
        };
        match u64::from_str_radix(i.as_str(), i.radix()) {
            Ok(n) if n >= min => Some(n),
            _ => {
                self.fail(doc, format!("expected a whole number of at least {min}"));
                None
            }
        }
    }

    /// The value as a whole number of at least `min` that fits in 32 bits.
    pub(crate) fn u32(&self, doc: &mut Doc<'_>, min: u32) -> Option<u32> {
        let n = self.uint(doc, u64::from(min))?;
        u32::try_from(n)
            .inspect_err(|_| self.fail(doc, "too large"))
            .ok()
    }

    /// Whether the value is a string, without recording anything.
    pub(crate) fn is_str(&self) -> bool {
        matches!(self.v.get_ref(), DeValue::String(_))
    }

    /// The value as an array, each item with its index in its path.
    pub(crate) fn array(&self, doc: &mut Doc<'_>) -> Option<Vec<Item<'a, 'i>>> {
        let DeValue::Array(a) = self.v.get_ref() else {
            self.wrong(doc, "an array");
            return None;
        };
        Some(
            a.iter()
                .enumerate()
                .map(|(i, v)| Item {
                    v,
                    path: self.path.index(i),
                })
                .collect(),
        )
    }

    /// The value as a table.
    pub(crate) fn table(&self, doc: &mut Doc<'_>) -> Option<Table<'a, 'i>> {
        let DeValue::Table(t) = self.v.get_ref() else {
            self.wrong(doc, "a table");
            return None;
        };
        Some(Table {
            t,
            span: self.span(),
            path: self.path.clone(),
            used: Vec::new(),
        })
    }

    /// The value parsed as a model type, refused with the type's reason and
    /// never the value itself.
    pub(crate) fn parse<T: FromStr<Err = ParseError>>(&self, doc: &mut Doc<'_>) -> Option<T> {
        let s = self.str(doc)?;
        s.parse()
            .map_err(|e: ParseError| self.fail(doc, format!("not a valid {}: {}", e.what, e.why)))
            .ok()
    }

    /// The value as an array of model values; an item that does not parse is
    /// recorded and left out.
    pub(crate) fn parse_all<T: FromStr<Err = ParseError>>(
        &self,
        doc: &mut Doc<'_>,
    ) -> Option<Vec<T>> {
        let items = self.array(doc)?;
        Some(items.iter().filter_map(|i| i.parse(doc)).collect())
    }

    /// The value as an array of strings.
    pub(crate) fn strings(&self, doc: &mut Doc<'_>) -> Option<Vec<(Item<'a, 'i>, &'a str)>> {
        let items = self.array(doc)?;
        Some(
            items
                .into_iter()
                .filter_map(|i| i.str(doc).map(|s| (i, s)))
                .collect(),
        )
    }

    /// The value as a calendar date: a TOML local date, `2026-11-05`, or the
    /// same written as a string (§FS-record.7).
    pub(crate) fn date(&self, doc: &mut Doc<'_>) -> Option<CalendarDate> {
        match self.v.get_ref() {
            DeValue::Datetime(d) if d.time.is_none() && d.offset.is_none() => {
                d.to_string().parse().ok().or_else(|| {
                    self.fail(doc, "not a calendar date");
                    None
                })
            }
            DeValue::Datetime(_) => {
                self.fail(doc, "a start date is a calendar date, with no time of day");
                None
            }
            DeValue::String(_) => self.parse(doc),
            _ => {
                self.wrong(doc, "a date, such as 2026-11-05");
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
