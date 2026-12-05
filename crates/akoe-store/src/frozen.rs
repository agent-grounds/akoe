//! The recipients of an accepted mail operation, read from its frozen bytes,
//! which count among the people the owner has written to (§AR-store.4,
//! §FS-record.7.2).
//!
//! The bytes are the RFC 5322 message Akoe rendered. Only the header section
//! is read: its folded lines are joined, and the addresses of `To`, `Cc` and
//! `Bcc` are taken from their angle brackets, or as they stand, in lower case.

/// The `To`, `Cc` and `Bcc` addresses of a frozen mail, lower case.
pub(crate) fn recipients(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for (name, value) in headers(&text) {
        if ["to", "cc", "bcc"].contains(&name.to_ascii_lowercase().as_str()) {
            out.extend(addresses(&value));
        }
    }
    out
}

/// The header fields, unfolded, up to the blank line that ends them.
fn headers(text: &str) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some((_, v)) = fields.last_mut() {
                v.push(' ');
                v.push_str(line.trim());
            }
            continue;
        }
        if let Some((n, v)) = line.split_once(':') {
            fields.push((n.trim().to_owned(), v.trim().to_owned()));
        }
    }
    fields
}

/// The addresses of an address-list value.
fn addresses(value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let (mut cur, mut quoted, mut angle) = (String::new(), false, false);
    for c in value.chars() {
        match c {
            '"' if !angle => quoted = !quoted,
            '<' if !quoted => angle = true,
            '>' if !quoted => angle = false,
            ',' if !quoted && !angle => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    parts.push(cur);
    parts
        .iter()
        .filter_map(|p| {
            let p = p.trim();
            let addr = match (p.rfind('<'), p.rfind('>')) {
                (Some(a), Some(b)) if a < b => &p[a + 1..b],
                _ => p.rsplit(':').next().unwrap_or(p).trim_end_matches(';'),
            };
            let addr = addr.trim();
            addr.contains('@').then(|| addr.to_lowercase())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipients_come_from_the_header_section_only() {
        // §AR-store.4: an accepted operation's recipients, from its frozen bytes.
        let mail = "From: Owner <owner@example.org>\r\n\
                    To: \"Orders, Supplier\" <Orders@Supplier.example.org>,\r\n \
                    sales@supplier.example.org\r\n\
                    Cc: Bo <bo@example.com>\r\n\
                    Subject: Re: Order 12\r\n\
                    \r\n\
                    To: body@example.org\r\n";
        assert_eq!(
            recipients(mail.as_bytes()),
            [
                "orders@supplier.example.org",
                "sales@supplier.example.org",
                "bo@example.com"
            ]
        );
        assert!(recipients(b"Subject: none\n\nbody").is_empty());
    }
}
