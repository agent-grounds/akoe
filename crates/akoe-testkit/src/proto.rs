//! The IMAP command syntax the scripted IMAP peer reads: atoms, quoted
//! strings, literals, parenthesized lists and sequence sets, as much of
//! RFC 3501 section 9 as Akoe's reader, sender and settle send (§AR-testing.3).
//! It holds a quoted string to that grammar as Gmail does: 7-bit, so an 8-bit
//! byte in one makes the command unparsable (§AR-networks.4.1).

/// One argument of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Arg {
    /// An atom, such as `UID` or `BODY.PEEK[HEADER.FIELDS (FROM)]`; a bracketed
    /// section stays inside its atom.
    Atom(String),
    /// A quoted string or a literal.
    Str(Vec<u8>),
    /// A parenthesized list.
    List(Vec<Arg>),
}

impl Arg {
    /// The text of an atom or a string.
    pub(crate) fn text(&self) -> Option<String> {
        match self {
            Arg::Atom(a) => Some(a.clone()),
            Arg::Str(s) => Some(String::from_utf8_lossy(s).into_owned()),
            Arg::List(_) => None,
        }
    }

    /// An atom in upper case, or the empty string.
    pub(crate) fn upper(&self) -> String {
        match self {
            Arg::Atom(a) => a.to_ascii_uppercase(),
            _ => String::new(),
        }
    }
}

/// Parses the arguments of one command line, a literal already spliced in.
pub(crate) fn parse(input: &[u8]) -> Result<Vec<Arg>, String> {
    let mut p = Parser { s: input, i: 0 };
    p.seq(None)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn seq(&mut self, end: Option<u8>) -> Result<Vec<Arg>, String> {
        let mut out = Vec::new();
        loop {
            while self.s.get(self.i) == Some(&b' ') {
                self.i += 1;
            }
            let Some(&c) = self.s.get(self.i) else {
                return match end {
                    None => Ok(out),
                    Some(_) => Err("an unclosed list".to_owned()),
                };
            };
            if Some(c) == end {
                self.i += 1;
                return Ok(out);
            }
            out.push(match c {
                b'(' => {
                    self.i += 1;
                    Arg::List(self.seq(Some(b')'))?)
                }
                b'"' => self.quoted()?,
                b')' => return Err("an unexpected )".to_owned()),
                _ => self.atom(),
            });
        }
    }

    fn quoted(&mut self) -> Result<Arg, String> {
        self.i += 1;
        let mut out = Vec::new();
        while let Some(&c) = self.s.get(self.i) {
            self.i += 1;
            match c {
                b'"' => return Ok(Arg::Str(out)),
                b'\\' => {
                    let &n = self.s.get(self.i).ok_or("an escape at the end")?;
                    self.i += 1;
                    out.push(n);
                }
                // RFC 3501's QUOTED-CHAR is a CHAR, %x01-7F; 8-bit goes only as a literal.
                c if c >= 0x80 => return Err("an 8-bit byte in a quoted string".to_owned()),
                _ => out.push(c),
            }
        }
        Err("an unclosed string".to_owned())
    }

    fn atom(&mut self) -> Arg {
        let start = self.i;
        let mut depth = 0usize;
        while let Some(&c) = self.s.get(self.i) {
            match c {
                b'[' => depth += 1,
                b']' => depth = depth.saturating_sub(1),
                b' ' | b'(' | b')' if depth == 0 => break,
                _ => {}
            }
            self.i += 1;
        }
        Arg::Atom(String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }
}

/// The size of a literal a line ends with, `{n}` or `{n+}`, and the line
/// before it.
pub(crate) fn literal_at_end(line: &[u8]) -> Option<(usize, &[u8])> {
    let open = line.iter().rposition(|b| *b == b'{')?;
    let inner = line.get(open + 1..line.len().checked_sub(1)?)?;
    if line.last() != Some(&b'}') {
        return None;
    }
    let digits = inner.strip_suffix(b"+").unwrap_or(inner);
    let n = std::str::from_utf8(digits).ok()?.parse().ok()?;
    Some((n, &line[..open]))
}

/// A sequence set, such as `1:3,7,10:*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SeqSet(Vec<(u32, Option<u32>)>);

impl SeqSet {
    /// Parses a set; `*` stands for the largest number in use.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        let mut out = Vec::new();
        for part in s.split(',') {
            let (a, b) = match part.split_once(':') {
                Some((a, b)) => (a, Some(b)),
                None => (part, None),
            };
            let num = |x: &str| -> Option<Option<u32>> {
                if x == "*" {
                    Some(None)
                } else {
                    x.parse().ok().map(Some)
                }
            };
            let a = num(a)?.unwrap_or(u32::MAX);
            match b {
                None => out.push((a, Some(a))),
                Some(b) => {
                    let b = num(b)?.unwrap_or(u32::MAX);
                    out.push((a.min(b), Some(a.max(b))));
                }
            }
        }
        Some(Self(out))
    }

    /// Whether `n` is in the set, where `max` is the largest number in use.
    pub(crate) fn contains(&self, n: u32, max: u32) -> bool {
        self.0.iter().any(|&(a, b)| {
            let a = if a == u32::MAX { max } else { a };
            let b = match b {
                Some(u32::MAX) | None => max,
                Some(b) => b,
            };
            a.min(b) <= n && n <= a.max(b)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fetch_line_parses_with_its_section() {
        let args = parse(b"FETCH 1:3 (UID BODY.PEEK[HEADER.FIELDS (FROM TO)] FLAGS)").unwrap();
        assert_eq!(args[0], Arg::Atom("FETCH".into()));
        let Arg::List(items) = &args[2] else {
            panic!("a list")
        };
        assert_eq!(
            items[1],
            Arg::Atom("BODY.PEEK[HEADER.FIELDS (FROM TO)]".into())
        );
        assert_eq!(items.len(), 3);
    }

    #[test]
    fn strings_and_literals() {
        let args = parse(br#"LOGIN "ana@example.org" "p\"w""#).unwrap();
        assert_eq!(args[2], Arg::Str(b"p\"w".to_vec()));
        assert_eq!(
            literal_at_end(b"APPEND \"Sent\" (\\Seen) {12}"),
            Some((12, &b"APPEND \"Sent\" (\\Seen) "[..]))
        );
        assert_eq!(literal_at_end(b"NOOP"), None);
        assert!(parse("SEARCH HEADER Message-ID \"<caf\u{e9}@x>\"".as_bytes()).is_err());
    }

    #[test]
    fn sequence_sets() {
        let s = SeqSet::parse("1:3,7,10:*").unwrap();
        assert!(s.contains(2, 12) && s.contains(7, 12) && s.contains(12, 12));
        assert!(!s.contains(5, 12));
        assert!(SeqSet::parse("4012,4015").unwrap().contains(4015, 5000));
    }
}
