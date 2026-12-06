//! How a command's arguments are written: a compact UID set, a quoted string
//! that can never end the command line it is written into (RFC 3501 section
//! 9, §AR-networks.4.1), and a name in modified UTF-7 (RFC 3501 section
//! 5.1.3), as a Gmail label is written (§AR-networks.7). An id in a quoted
//! string is 7-bit, since that grammar's `QUOTED-CHAR` is, and a server
//! holding to it refuses the command.

use akoe_model::NativeId;

/// The UIDs as a compact set, such as `4012,4015:4017`.
pub(crate) fn uid_set(uids: &[u32]) -> String {
    let mut sorted: Vec<u32> = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        let mut end = start;
        while i + 1 < sorted.len() && sorted[i + 1] == end + 1 {
            i += 1;
            end = sorted[i];
        }
        out.push(if start == end {
            start.to_string()
        } else {
            format!("{start}:{end}")
        });
        i += 1;
    }
    out.join(",")
}

fn escaped(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A native id as an IMAP quoted string, or `None` where it holds a byte
/// past 7-bit, which a quoted string does not carry; a native id holds no
/// control character, so it cannot end the command line it is written into.
pub(crate) fn quote_id(id: &NativeId) -> Option<String> {
    id.as_str().is_ascii().then(|| escaped(id.as_str()))
}

/// Modified BASE64's alphabet: BASE64's with `,` for `/` (RFC 3501 section 5.1.3).
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+,";

/// Writes `run`, UTF-16 code units, as `&`, their bytes in modified BASE64
/// with no padding, and `-`, and empties it.
fn shift(out: &mut String, run: &mut Vec<u16>) {
    if run.is_empty() {
        return;
    }
    let bytes: Vec<u8> = run.drain(..).flat_map(u16::to_be_bytes).collect();
    out.push('&');
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(char::from(BASE64[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out.push('-');
}

/// `s` in IMAP's modified UTF-7 (RFC 3501 section 5.1.3), which is 7-bit:
/// printable ASCII as itself, `&` as `&-`, and each run of any other
/// character as its UTF-16 in modified BASE64 between `&` and `-`.
pub(crate) fn utf7(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run: Vec<u16> = Vec::new();
    for c in s.chars() {
        if (' '..='~').contains(&c) {
            shift(&mut out, &mut run);
            match c {
                '&' => out.push_str("&-"),
                c => out.push(c),
            }
        } else {
            run.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        }
    }
    shift(&mut out, &mut run);
    out
}

/// Text as an IMAP quoted string, or `None` where it holds a control
/// character: a quoted string carries no CR or LF (RFC 3501 section 9), and
/// one written raw would end the command and start another.
pub(crate) fn quote(s: &str) -> Option<String> {
    (!s.chars().any(char::is_control)).then(|| escaped(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uid_sets_are_compact() {
        assert_eq!(uid_set(&[4015, 4012, 4016, 4017]), "4012,4015:4017");
        assert_eq!(uid_set(&[7]), "7");
        assert_eq!(quote("<a\"1@x>").unwrap(), "\"<a\\\"1@x>\"");
        let id: NativeId = "<a\"1@x>".parse().unwrap();
        assert_eq!(quote_id(&id).unwrap(), "\"<a\\\"1@x>\"");
        let eai: NativeId = "<1@m\u{fc}nchen.example.org>".parse().unwrap();
        assert_eq!(quote_id(&eai), None, "§AR-networks.4.1: 7-bit only");
    }

    #[test]
    fn no_quoted_string_carries_a_line_break() {
        // §AR-networks.4.1: a label with CR LF would start a command of its own.
        for s in [
            "Leads\r\nA1 UID MOVE 1:* Trash",
            "a\nb",
            "a\rb",
            "a\0b",
            "a\tb",
        ] {
            assert_eq!(quote(s), None, "{s:?}");
        }
        assert_eq!(quote("Café \\ \"x\"").unwrap(), "\"Café \\\\ \\\"x\\\"\"");
    }

    #[test]
    fn a_name_past_ascii_is_written_in_modified_utf7() {
        // §AR-networks.7's example: Suppliers/Café is written Suppliers/Caf&AOk-.
        assert_eq!(utf7("Suppliers/Café"), "Suppliers/Caf&AOk-");
        // RFC 3501 section 5.1.3: & as &-, a run past ASCII as one base64 run.
        assert_eq!(utf7("Leads & Co"), "Leads &- Co");
        assert_eq!(
            utf7("~peter/mail/台北/日本語"),
            "~peter/mail/&U,BTFw-/&ZeVnLIqe-"
        );
        assert_eq!(utf7("🎉"), "&2DzfiQ-");
        assert_eq!(utf7("suppliers"), "suppliers");
    }
}
