//! What a mail reply says, read from the newest message's headers
//! (§FS-sending.11): Reply All's recipients, less the owner's identities; the
//! subject prefixed `Re: ` once; and the `In-Reply-To` and `References` that
//! keep it in the thread (§FS-names.2), an id past 7-bit written as it was
//! (§FS-sending.11.1, §AR-networks.4.1).

use lettre::message::header::{HeaderName, HeaderValue};

use akoe_model::NativeId;
use akoe_model::diagnosis::Refusal;
use akoe_model::mail::MailHeaders;

use crate::headers::is_digest;
use crate::render::{mailbox, unrenderable};

/// The newest message's subject, prefixed `Re: ` once.
pub(crate) fn re(subject: Option<&str>) -> String {
    let s = subject.unwrap_or("").trim();
    // Bytes, not a str slice: byte 3 may fall inside a character.
    let already = s
        .as_bytes()
        .get(..3)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"re:"));
    if already {
        s.to_owned()
    } else {
        format!("Re: {s}")
    }
}

fn push_unique(out: &mut Vec<String>, a: &str, skip: &[String]) {
    let a = a.to_lowercase();
    if !out.contains(&a) && !skip.contains(&a) {
        out.push(a);
    }
}

/// Reply All's recipients: `(to, cc)`, less the owner's identities. Where
/// the newest message is the owner's own, it goes to that message's
/// recipients, as a mail client answers its own message. A recipient other
/// than the sender that no mail can be addressed to, such as a local-only
/// `sales` or a domain with an empty label, is left out, as a mail client
/// leaves it, rather than refuse every reply in the thread. A sender that
/// cannot be addressed, or none at all, as a `(no-from)` mail has, leaves no
/// one to answer and refuses the reply (§FS-sending.11.1, §FS-names.4.4.1).
pub(crate) fn reply_all(
    h: &MailHeaders,
    owner: &[String],
) -> Result<(Vec<String>, Vec<String>), Refusal> {
    let no_sender = || unrenderable("the sender's address does not parse");
    let owner: Vec<String> = owner.iter().map(|o| o.to_lowercase()).collect();
    let sender = if h.reply_to.is_empty() {
        &h.from
    } else {
        &h.reply_to
    };
    let mut to = Vec::new();
    for a in sender {
        push_unique(&mut to, a, &owner);
    }
    // A message no one sent is no message of the owner's (§FS-names.4.4.1).
    if sender.is_empty() || to.iter().any(|a| mailbox(a).is_err()) {
        return Err(no_sender());
    }
    let others = |a: &&String| mailbox(a).is_ok();
    let mut cc = Vec::new();
    if to.is_empty() {
        for a in h.to.iter().filter(others) {
            push_unique(&mut to, a, &owner);
        }
        for a in h.cc.iter().filter(others) {
            push_unique(&mut cc, a, &[owner.clone(), to.clone()].concat());
        }
    } else {
        for a in h.to.iter().chain(&h.cc).filter(others) {
            push_unique(&mut cc, a, &[owner.clone(), to.clone()].concat());
        }
    }
    Ok((to, cc))
}

/// Whether a reply may name `id`: not a digest Akoe made, which no other
/// client knows, nor one read with U+FFFD for bytes that were not UTF-8,
/// which is not the id its sender wrote (§AR-networks.4.1).
fn nameable(id: &NativeId) -> bool {
    !is_digest(id) && !id.as_str().contains('\u{fffd}')
}

/// The `References` of a reply: the newest message's, then its id, each one
/// a reply may name. An older id past 7-bit is named only where the newest
/// message's own is past 7-bit too, which needs `SMTPUTF8` anyway: a reply to
/// a 7-bit id stays 7-bit, so a server without it sends the reply, whatever
/// ids the thread began under (§FS-sending.11.1, §AR-networks.4.1).
fn references(h: &MailHeaders) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let parent = h.message_id.as_ref().filter(|id| nameable(id));
    let utf8 = parent.is_some_and(|id| !id.as_str().is_ascii());
    let older = if h.references.is_empty() {
        &h.in_reply_to
    } else {
        &h.references
    };
    let older = older
        .iter()
        .filter(|id| nameable(id) && (utf8 || id.as_str().is_ascii()));
    for id in older.chain(parent) {
        if !out.iter().any(|o| o == id.as_str()) {
            out.push(id.as_str().to_owned());
        }
    }
    out
}

/// The `In-Reply-To` or `References` naming `ids`. An id past 7-bit is
/// written as it was, in UTF-8 (RFC 6532), one id to a line, where lettre
/// would write an RFC 2047 encoded word that no reader takes for an id; a
/// native id holds no whitespace or control character, so no id can end the
/// header (§AR-networks.4.1).
fn threading(name: &'static str, ids: &[String]) -> HeaderValue {
    let name = HeaderName::new_from_ascii_str(name);
    let raw = ids.join(" ");
    if raw.is_ascii() {
        HeaderValue::new(name, raw)
    } else {
        HeaderValue::dangerous_new_pre_encoded(name, raw, ids.join("\r\n "))
    }
}

/// The `In-Reply-To` and `References` of a reply to `h`, each where it names
/// an id.
pub(crate) fn threading_headers(h: &MailHeaders) -> Vec<HeaderValue> {
    let mut out = Vec::new();
    if let Some(parent) = h.message_id.as_ref().filter(|id| nameable(id)) {
        out.push(threading("In-Reply-To", &[parent.as_str().to_owned()]));
    }
    let refs = references(h);
    if !refs.is_empty() {
        out.push(threading("References", &refs));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers() -> MailHeaders {
        MailHeaders {
            message_id: Some("<o12@supplier.example.org>".parse().unwrap()),
            references: vec!["<a0@example.org>".parse().unwrap()],
            in_reply_to: vec![],
            subject: Some("Order 12".into()),
            from: vec!["orders@supplier.example.org".into()],
            reply_to: vec![],
            to: vec![
                "owner@example.org".into(),
                "sales@supplier.example.org".into(),
            ],
            cc: vec![],
        }
    }

    #[test]
    fn reply_all_answers_the_sender_and_copies_the_rest() {
        // §FS-sending.11's example: to orders@, cc sales@, never the owner.
        let owner = ["owner@example.org".to_owned()];
        let (to, cc) = reply_all(&headers(), &owner).unwrap();
        assert_eq!(to, vec!["orders@supplier.example.org"]);
        assert_eq!(cc, vec!["sales@supplier.example.org"]);
        let mut h = headers();
        h.from = vec!["noreply@supplier.example.org".into()];
        h.reply_to = vec!["sales@supplier.example.org".into()];
        let (to, cc) = reply_all(&h, &owner).unwrap();
        assert_eq!(to, vec!["sales@supplier.example.org"]);
        assert!(cc.is_empty());
        let mut own = headers();
        own.from = owner.to_vec();
        own.to = vec!["ana@example.org".into()];
        own.cc = vec!["bo@example.org".into()];
        assert_eq!(
            reply_all(&own, &owner),
            Ok((
                vec!["ana@example.org".into()],
                vec!["bo@example.org".into()]
            ))
        );
    }

    #[test]
    fn a_reply_to_a_mail_with_no_sender_address_is_refused() {
        // §FS-names.4.4.1: a `(no-from)` mail names no one, so it is not the owner's own and
        // there is no one to answer (§FS-sending.11.1); its Cc alone never gets the reply.
        let owner = ["owner@example.org".to_owned()];
        let mut desk = headers();
        desk.from = vec![];
        desk.cc = vec!["bo@example.com".into()];
        let refused = Err(unrenderable("the sender's address does not parse"));
        assert_eq!(reply_all(&desk, &owner), refused);
        desk.reply_to = vec!["sales".into()];
        assert_eq!(reply_all(&desk, &owner), refused);
        desk.reply_to = vec!["orders@supplier.example.org".into()];
        assert!(reply_all(&desk, &owner).is_ok());
    }

    #[test]
    fn a_subject_whose_third_byte_is_inside_a_character_gets_re_once() {
        // §AR-networks.4: the reply takes the newest message's decoded Subject,
        // so any UTF-8 reaches `re` (§FS-sending.11).
        for s in [
            "Привет",
            "Grüße aus Berlin",
            "Ελληνικά",
            "1€ offer",
            "🎉 Party",
            "שלום",
            "مرحبا",
        ] {
            assert_eq!(re(Some(s)), format!("Re: {s}"));
        }
        assert_eq!(re(Some("re:Привет")), "re:Привет");
        assert_eq!(re(Some("Ré")), "Re: Ré");
        assert_eq!(re(Some("ü")), "Re: ü");
    }

    #[test]
    fn the_subject_gets_re_once_and_references_end_with_the_parent() {
        assert_eq!(re(Some("Order 12")), "Re: Order 12");
        assert_eq!(re(Some("RE: Order 12")), "RE: Order 12");
        assert_eq!(
            references(&headers()),
            vec!["<a0@example.org>", "<o12@supplier.example.org>"]
        );
    }

    #[test]
    fn references_name_an_eight_bit_id_but_not_one_read_mangled_or_a_digest() {
        // §AR-networks.4.1: an id past 7-bit is named raw; U+FFFD and a digest are no one's id.
        let mut h = headers();
        h.references = vec![
            "<\u{fffd}t\u{fffd}@spam.example.org>".parse().unwrap(),
            "akoe-digest:00112233445566778899aabbccddeeff"
                .parse()
                .unwrap(),
            "<0@m\u{fc}nchen.example.org>".parse().unwrap(),
        ];
        h.message_id = Some("<1@m\u{fc}nchen.example.org>".parse().unwrap());
        assert_eq!(
            references(&h),
            vec![
                "<0@m\u{fc}nchen.example.org>",
                "<1@m\u{fc}nchen.example.org>"
            ]
        );
    }

    #[test]
    fn references_of_a_reply_to_a_seven_bit_id_name_no_older_eight_bit_one() {
        // §AR-networks.4.1: a reply to a 7-bit id stays 7-bit, whatever ids the thread began
        // under, so a server without SMTPUTF8 sends it (§FS-sending.11.1).
        let mut h = headers();
        h.references = vec![
            "<0@m\u{fc}nchen.example.org>".parse().unwrap(),
            "<a1@example.org>".parse().unwrap(),
        ];
        assert_eq!(
            references(&h),
            vec!["<a1@example.org>", "<o12@supplier.example.org>"]
        );
        h.references = vec![];
        h.in_reply_to = vec!["<0@m\u{fc}nchen.example.org>".parse().unwrap()];
        assert_eq!(references(&h), vec!["<o12@supplier.example.org>"]);
    }
}
