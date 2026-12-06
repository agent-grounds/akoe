//! Addresses as a mail writes them: the addr-spec of each mailbox, a quoted
//! local part with its quotes, and the author a message is reported by, with
//! the display name of the mailbox it is read from (§AR-networks.4.1,
//! §FS-names.4.4, §FS-names.4.4.1).

use mail_parser::{Addr, Address};

/// The addr-spec of each mailbox in `a`, as written. mail-parser reads a
/// bare quoted local part, `"john doe"@example.org`, as a display name and
/// `@example.org`, so where the field `raw` holds the quoted form, the local
/// part is put back (§AR-networks.4.1).
pub(crate) fn addr_specs(a: Option<&Address<'_>>, raw: Option<&str>) -> Vec<String> {
    let unfolded = unfold(raw);
    let Some(a) = a else {
        return Vec::new();
    };
    a.iter()
        .filter_map(|x| {
            let address = x.address()?;
            Some(requoted(x, &unfolded).unwrap_or_else(|| address.to_owned()))
        })
        .collect()
}

fn unfold(raw: Option<&str>) -> String {
    raw.unwrap_or_default().replace(['\r', '\n'], "")
}

/// The bare quoted local part mail-parser read as `x`'s display name, put
/// back before its `@domain`, where the field, `unfolded`, holds it so.
fn requoted(x: &Addr<'_>, unfolded: &str) -> Option<String> {
    let address = x.address().filter(|a| a.starts_with('@'))?;
    let n = x.name()?;
    let quoted = format!(
        "\"{}\"{address}",
        n.replace('\\', "\\\\").replace('"', "\\\"")
    );
    unfolded.contains(quoted.as_str()).then_some(quoted)
}

/// The display name of the `From` mailbox a message's author is read from,
/// the first holding an address, in `a` with the field `raw`: none where it
/// has none, or where its name is a bare quoted local part mail-parser read
/// as one, never the name of an entry with no address (§AR-networks.4.1).
pub(crate) fn author_name(a: Option<&Address<'_>>, raw: Option<&str>) -> Option<String> {
    let unfolded = unfold(raw);
    let x = a?.iter().find(|x| x.address().is_some())?;
    if requoted(x, &unfolded).is_some() {
        return None;
    }
    x.name().map(str::to_owned)
}

/// A mail address as an author: as written, but with each byte of a
/// whitespace or control character, which only a quoted local part holds
/// and an author may not (§FS-interfaces.1.2.1), as `%` and two hex digits,
/// so `"bo smith"@example.org` is `"bo%20smith"@example.org` (§FS-names.4.4.1).
pub(crate) fn author_form(address: &str) -> String {
    let mut out = String::with_capacity(address.len());
    for c in address.chars() {
        if c.is_whitespace() || c.is_control() {
            let mut bytes = [0; 4];
            for b in c.encode_utf8(&mut bytes).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The addr-spec of each mailbox in `a`, in lower case.
pub(crate) fn addresses(a: Option<&Address<'_>>, raw: Option<&str>) -> Vec<String> {
    addr_specs(a, raw)
        .iter()
        .map(|s| s.to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_author_writes_whitespace_and_control_characters_in_hex() {
        // §FS-names.4.4.1: an author holds no whitespace, so its bytes are written in hex.
        let cases = [
            (
                "\"bo smith\"@supplier.example.org",
                "\"bo%20smith\"@supplier.example.org",
            ),
            ("\"a\tb\u{3000}c\"@x.org", "\"a%09b%E3%80%80c\"@x.org"),
            ("cy@example.org", "cy@example.org"),
        ];
        for (address, author) in cases {
            assert_eq!(author_form(address), author);
        }
    }
}
