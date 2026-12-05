//! Synthetic mail for the peers' folders: RFC 5322 messages built from parts,
//! with example.org addresses and names like Ana, Bo and Cy, never anything
//! real (§FS-privacy.3, §AR-testing.3).

use crate::sasl;

/// A message under construction.
#[derive(Debug, Clone, Default)]
pub struct Mail {
    headers: Vec<(String, String)>,
    text: Option<String>,
    html: Option<String>,
    attachments: Vec<Part>,
    inline: Vec<Part>,
}

#[derive(Debug, Clone)]
struct Part {
    name: String,
    media_type: String,
    bytes: Vec<u8>,
}

const BOUNDARY: &str = "akoe-testkit-boundary";

impl Mail {
    /// A message with no headers and no body yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a header as written.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// `Message-ID`.
    pub fn id(self, id: &str) -> Self {
        self.header("Message-ID", id)
    }

    /// `From`.
    pub fn from(self, v: &str) -> Self {
        self.header("From", v)
    }

    /// `To`.
    pub fn to(self, v: &str) -> Self {
        self.header("To", v)
    }

    /// `Cc`.
    pub fn cc(self, v: &str) -> Self {
        self.header("Cc", v)
    }

    /// `Bcc`, as a Sent copy keeps it.
    pub fn bcc(self, v: &str) -> Self {
        self.header("Bcc", v)
    }

    /// `Subject`.
    pub fn subject(self, v: &str) -> Self {
        self.header("Subject", v)
    }

    /// `Date`, in RFC 5322 form.
    pub fn date(self, v: &str) -> Self {
        self.header("Date", v)
    }

    /// `In-Reply-To`.
    pub fn in_reply_to(self, v: &str) -> Self {
        self.header("In-Reply-To", v)
    }

    /// `References`.
    pub fn references(self, v: &str) -> Self {
        self.header("References", v)
    }

    /// The plain-text body.
    pub fn text(mut self, text: &str) -> Self {
        self.text = Some(text.to_owned());
        self
    }

    /// An HTML body, beside or instead of the plain one.
    pub fn html(mut self, html: &str) -> Self {
        self.html = Some(html.to_owned());
        self
    }

    /// A file sent as an attachment.
    pub fn attach(mut self, name: &str, media_type: &str, bytes: &[u8]) -> Self {
        self.attachments.push(Part {
            name: name.to_owned(),
            media_type: media_type.to_owned(),
            bytes: bytes.to_vec(),
        });
        self
    }

    /// An image the HTML draws inline as `cid:<cid>`, such as a signature's
    /// logo; never reported as an attachment (§AR-networks.4).
    pub fn inline_image(mut self, cid: &str, media_type: &str, bytes: &[u8]) -> Self {
        self.inline.push(Part {
            name: cid.to_owned(),
            media_type: media_type.to_owned(),
            bytes: bytes.to_vec(),
        });
        self
    }

    /// The message's bytes, lines ending in CRLF.
    pub fn build(&self) -> Vec<u8> {
        let mut out = String::new();
        for (n, v) in &self.headers {
            out.push_str(&format!("{n}: {v}\r\n"));
        }
        out.push_str("MIME-Version: 1.0\r\n");
        let body = self.body();
        if self.attachments.is_empty() {
            out.push_str(&body);
        } else {
            out.push_str(&format!(
                "Content-Type: multipart/mixed; boundary=\"{BOUNDARY}-m\"\r\n\r\n"
            ));
            out.push_str(&format!("--{BOUNDARY}-m\r\n{body}\r\n"));
            for a in &self.attachments {
                out.push_str(&format!(
                    "--{BOUNDARY}-m\r\nContent-Type: {}; name=\"{}\"\r\n\
                     Content-Disposition: attachment; filename=\"{}\"\r\n\
                     Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
                    a.media_type,
                    a.name,
                    a.name,
                    sasl::encode(&a.bytes)
                ));
            }
            out.push_str(&format!("--{BOUNDARY}-m--\r\n"));
        }
        out.into_bytes()
    }

    fn body(&self) -> String {
        let text = |t: &str| {
            format!(
                "Content-Type: text/plain; charset=utf-8\r\n\
                 Content-Transfer-Encoding: 8bit\r\n\r\n{}\r\n",
                t.replace('\n', "\r\n")
            )
        };
        let html = |h: &str| {
            let part = format!(
                "Content-Type: text/html; charset=utf-8\r\n\
                 Content-Transfer-Encoding: 8bit\r\n\r\n{h}\r\n"
            );
            if self.inline.is_empty() {
                return part;
            }
            let mut out = format!(
                "Content-Type: multipart/related; boundary=\"{BOUNDARY}-r\"\r\n\r\n\
                 --{BOUNDARY}-r\r\n{part}"
            );
            for i in &self.inline {
                out.push_str(&format!(
                    "--{BOUNDARY}-r\r\nContent-Type: {}\r\nContent-ID: <{}>\r\n\
                     Content-Disposition: inline\r\nContent-Transfer-Encoding: base64\r\n\r\n\
                     {}\r\n",
                    i.media_type,
                    i.name,
                    sasl::encode(&i.bytes)
                ));
            }
            out.push_str(&format!("--{BOUNDARY}-r--\r\n"));
            out
        };
        match (&self.text, &self.html) {
            (Some(t), Some(h)) => format!(
                "Content-Type: multipart/alternative; boundary=\"{BOUNDARY}-a\"\r\n\r\n\
                 --{BOUNDARY}-a\r\n{}--{BOUNDARY}-a\r\n{}--{BOUNDARY}-a--\r\n",
                text(t),
                html(h)
            ),
            (None, Some(h)) => html(h),
            (Some(t), None) => text(t),
            (None, None) => text(""),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_mail_has_its_headers_then_its_text() {
        let raw = Mail::new()
            .id("<a1@supplier.example.org>")
            .from("Ana <ana@example.org>")
            .text("Hello")
            .build();
        let s = String::from_utf8(raw).unwrap();
        assert!(s.starts_with("Message-ID: <a1@supplier.example.org>\r\nFrom: Ana"));
        assert!(s.ends_with("\r\n\r\nHello\r\n"));
    }

    #[test]
    fn attachments_make_a_mixed_message() {
        let raw = Mail::new()
            .text("see attached")
            .attach("invoice.pdf", "application/pdf", b"%PDF")
            .build();
        let s = String::from_utf8(raw).unwrap();
        assert!(s.contains("multipart/mixed"));
        assert!(s.contains("filename=\"invoice.pdf\""));
        assert!(s.contains("JVBERg=="));
    }
}
