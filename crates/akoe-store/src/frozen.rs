//! The recipients of an accepted mail operation, read from its frozen bytes,
//! which count among the people the owner has written to (§AR-store.4,
//! §FS-record.7.2), and its headers, which a reply to it is rendered against
//! until a read shows it (§AR-networks.4).
//!
//! The bytes are the RFC 5322 message Akoe rendered. Only the header section
//! is read: its folded lines are joined, and the addresses of `To`, `Cc` and
//! `Bcc` are taken from their angle brackets, or as they stand, in lower case.

use akoe_model::NativeId;
use akoe_model::mail::MailHeaders;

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

/// The threading and reply headers of a frozen mail; its `Subject` as Akoe
/// wrote it.
pub(crate) fn mail_headers(bytes: &[u8]) -> MailHeaders {
    let text = String::from_utf8_lossy(bytes);
    let fields = headers(&text);
    let value = |name: &str| {
        fields
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    let ids = |name: &str| -> Vec<NativeId> {
        value(name)
            .map(|v| {
                v.split_whitespace()
                    .filter_map(|t| t.parse().ok())
                    .collect()
            })
            .unwrap_or_default()
    };
    let addrs = |name: &str| value(name).map(addresses).unwrap_or_default();
    MailHeaders {
        message_id: ids("Message-ID").into_iter().next(),
        references: ids("References"),
        in_reply_to: ids("In-Reply-To"),
        subject: value("Subject").map(str::to_owned),
        from: addrs("From"),
        reply_to: addrs("Reply-To"),
        to: addrs("To"),
        cc: addrs("Cc"),
    }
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

    #[test]
    fn a_frozen_mail_gives_the_headers_a_reply_needs() {
        // §AR-networks.4: Akoe's own accepted mail, before a read shows it.
        let mail = "From: Owner <owner@example.org>\r\n\
                    To: Bo <bo@example.com>\r\n\
                    Subject: Re: Order 12\r\n\
                    Message-ID: <akoe.10.ab@example.org>\r\n\
                    In-Reply-To: <b1@example.com>\r\n\
                    References: <a1@example.com>\r\n <b1@example.com>\r\n\
                    \r\n\
                    Message-ID: <body@example.org>\r\n";
        let h = mail_headers(mail.as_bytes());
        assert_eq!(h.message_id.unwrap().as_str(), "<akoe.10.ab@example.org>");
        assert_eq!(h.references.len(), 2);
        assert_eq!(h.in_reply_to[0].as_str(), "<b1@example.com>");
        assert_eq!(h.from, ["owner@example.org"]);
        assert_eq!(h.to, ["bo@example.com"]);
        assert_eq!(h.subject.as_deref(), Some("Re: Order 12"));
    }
}
