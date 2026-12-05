//! A message's words and files as every read reports them, from the bytes a
//! `BODY.PEEK[]` returned, held in memory for one answer only
//! (§AR-networks.4, §FS-interfaces.3.4, §FS-record.1.1).
//!
//! The words are the first `text/plain` part, decoded by its transfer
//! encoding and charset, or else the first `text/html` part rendered to plain
//! text, whole, quoted history included. The files are the parts sent as
//! attachments or with a file name, other than the part the words came from
//! and an inline part the HTML draws by `Content-ID`.

use mail_parser::decoders::html::html_to_text;
use mail_parser::{MessageParser, MessagePart, MimeHeaders, PartType};

use akoe_model::message::{Attachment, file_kind};

/// What a body fetch gives the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Body {
    /// The message's text.
    pub(crate) words: String,
    /// Its files, by name.
    pub(crate) attachments: Vec<Attachment>,
    /// The display name its `From` gives, reported as `author_name`.
    pub(crate) author_name: Option<String>,
}

fn is_attachment_disposition(p: &MessagePart<'_>) -> bool {
    p.content_disposition()
        .is_some_and(|cd| cd.ctype().eq_ignore_ascii_case("attachment"))
}

fn is_plain(p: &MessagePart<'_>) -> bool {
    p.content_type().is_none_or(|ct| {
        ct.ctype().eq_ignore_ascii_case("text")
            && ct.subtype().is_none_or(|s| s.eq_ignore_ascii_case("plain"))
    })
}

/// Reads a whole message; a message that does not parse has empty words and
/// no known files.
pub(crate) fn parse(raw: &[u8]) -> Body {
    let Some(m) = MessageParser::default().parse(raw) else {
        return Body {
            words: String::new(),
            attachments: Vec::new(),
            author_name: None,
        };
    };
    let mut text: Option<(usize, String)> = None;
    let mut html: Option<(usize, String)> = None;
    for (i, p) in m.parts.iter().enumerate() {
        if is_attachment_disposition(p) {
            continue;
        }
        match &p.body {
            PartType::Text(t) if text.is_none() && is_plain(p) => text = Some((i, t.to_string())),
            PartType::Html(h) if html.is_none() => html = Some((i, h.to_string())),
            _ => {}
        }
    }
    let html_source = html.as_ref().map(|(_, h)| h.clone()).unwrap_or_default();
    let (words_part, words) = match (text, html) {
        (Some((i, t)), _) => (Some(i), t),
        (None, Some((i, h))) => (Some(i), html_to_text(&h)),
        (None, None) => (None, String::new()),
    };
    let mut attachments = Vec::new();
    for (i, p) in m.parts.iter().enumerate() {
        if Some(i) == words_part || matches!(p.body, PartType::Multipart(_)) {
            continue;
        }
        let named = p.attachment_name();
        if named.is_none() && !is_attachment_disposition(p) {
            continue;
        }
        let drawn_inline = p
            .content_id()
            .map(|id| id.trim_matches(|c| c == '<' || c == '>'))
            .is_some_and(|id| !id.is_empty() && html_source.contains(&format!("cid:{id}")));
        if drawn_inline && !is_attachment_disposition(p) {
            continue;
        }
        let media_type = p.content_type().map(|ct| match ct.subtype() {
            Some(s) => format!("{}/{}", ct.ctype(), s).to_lowercase(),
            None => ct.ctype().to_lowercase(),
        });
        attachments.push(Attachment {
            name: named.unwrap_or(file_kind::FILE).to_owned(),
            media_type,
            size: Some(p.len() as u64),
        });
    }
    let author_name = m
        .from()
        .and_then(|a| a.first())
        .and_then(|a| a.name())
        .map(str::to_owned);
    Body {
        words,
        attachments,
        author_name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_the_first_plain_part_and_files_are_named_parts() {
        let raw = b"MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
--b\r\nContent-Type: text/plain; charset=iso-8859-1\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\r\nCaf=E9 au lait\r\n\
--b\r\nContent-Type: application/pdf; name=\"invoice.pdf\"\r\n\
Content-Disposition: attachment; filename=\"invoice.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\nJVBERg==\r\n--b--\r\n";
        let b = parse(raw);
        assert_eq!(b.words.trim_end(), "Café au lait");
        assert_eq!(b.attachments.len(), 1);
        assert_eq!(b.attachments[0].name, "invoice.pdf");
        assert_eq!(
            b.attachments[0].media_type.as_deref(),
            Some("application/pdf")
        );
        assert_eq!(b.attachments[0].size, Some(4));
    }

    #[test]
    fn html_alone_is_rendered_and_its_inline_logo_is_no_file() {
        let raw = b"MIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"r\"\r\n\r\n\
--r\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<p>Thanks, <b>confirmed</b>.</p><img src=\"cid:logo@example.org\">\r\n\
--r\r\nContent-Type: image/png\r\nContent-ID: <logo@example.org>\r\n\
Content-Disposition: inline; filename=\"logo.png\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\niVBORw==\r\n--r--\r\n";
        let b = parse(raw);
        assert!(b.words.contains("Thanks, confirmed."), "{}", b.words);
        assert!(b.attachments.is_empty());
    }
}
