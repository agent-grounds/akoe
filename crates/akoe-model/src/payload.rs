//! An operation's payload and the identity admission matches it by
//! (§AR-ledger.1, §FS-interfaces.4.1).
//!
//! A reply's identity is its trimmed text. A send's is its frozen payload: the
//! recipients, To and Cc, the subject, the label, the body's bytes and, for
//! `--reply-to`, the descriptor; never the command line, the `--body-file` path
//! or `--as`, which is provenance. The store keeps the identity and its hash;
//! a purge keeps only the hash, so an identical request is still recognised
//! (§FS-record.4.2).

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::descriptor::ReplyDescriptor;

/// What `akoe send` freezes (§FS-interfaces.4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendPayload {
    /// `--to`, in the order given.
    pub to: Vec<String>,
    /// `--cc`, mail only, in the order given.
    pub cc: Vec<String>,
    /// `--subject`, mail only.
    pub subject: Option<String>,
    /// `--label`.
    pub label: Option<String>,
    /// The body's bytes.
    pub body: String,
    /// `--reply-to`, in place of a new conversation's recipients.
    pub reply_to: Option<ReplyDescriptor>,
}

/// An operation's payload (§FS-sending.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Payload {
    /// A reply's text, as ephor sent it.
    Reply {
        /// The text.
        text: String,
    },
    /// A send's frozen payload.
    Send(SendPayload),
}

/// The part of a send's payload in which two requests under one caller key
/// differ, which the refusal names (§FS-sending.7, §AR-rpc.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PayloadPart {
    /// The recipients, To or Cc.
    Recipients,
    /// The subject.
    Subject,
    /// The label.
    Label,
    /// The body.
    Body,
    /// The `--reply-to` descriptor.
    ReplyTarget,
    /// Unknown, as after a purge kept only the hash.
    Payload,
}

impl fmt::Display for PayloadPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PayloadPart::Recipients => "different recipients",
            PayloadPart::Subject => "a different subject",
            PayloadPart::Label => "a different label",
            PayloadPart::Body => "a different body",
            PayloadPart::ReplyTarget => "a different reply target",
            PayloadPart::Payload => "a different payload",
        })
    }
}

impl SendPayload {
    /// The first part in which `other` differs, if any.
    pub fn first_difference(&self, other: &SendPayload) -> Option<PayloadPart> {
        if self.to != other.to || self.cc != other.cc {
            Some(PayloadPart::Recipients)
        } else if self.subject != other.subject {
            Some(PayloadPart::Subject)
        } else if self.label != other.label {
            Some(PayloadPart::Label)
        } else if self.body != other.body {
            Some(PayloadPart::Body)
        } else if self.reply_to != other.reply_to {
            Some(PayloadPart::ReplyTarget)
        } else {
            None
        }
    }
}

/// A request's identity in a canonical byte form, which admission compares
/// and the store hashes (§AR-ledger.1).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Identity(Vec<u8>);

/// The SHA-256 of an [`Identity`], printed as lower-case hex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdentityHash(pub [u8; 32]);

fn field(out: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
    out.push(tag);
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

impl Identity {
    /// A reply's identity: its trimmed text.
    pub fn reply(text: &str) -> Self {
        let mut out = Vec::new();
        field(&mut out, b'R', text.trim().as_bytes());
        Self(out)
    }

    /// A send's identity: its frozen payload, length-prefixed field by field.
    pub fn send(p: &SendPayload) -> Self {
        let mut out = vec![b'S'];
        for to in &p.to {
            field(&mut out, b't', to.as_bytes());
        }
        for cc in &p.cc {
            field(&mut out, b'c', cc.as_bytes());
        }
        if let Some(s) = &p.subject {
            field(&mut out, b's', s.as_bytes());
        }
        if let Some(l) = &p.label {
            field(&mut out, b'l', l.as_bytes());
        }
        field(&mut out, b'b', p.body.as_bytes());
        if let Some(d) = &p.reply_to {
            field(&mut out, b'd', d.to_json().as_bytes());
        }
        Self(out)
    }

    /// The identity of `payload`.
    pub fn of(payload: &Payload) -> Self {
        match payload {
            Payload::Reply { text } => Self::reply(text),
            Payload::Send(p) => Self::send(p),
        }
    }

    /// The canonical bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The hash the store keeps beside it, and alone after a purge.
    pub fn hash(&self) -> IdentityHash {
        IdentityHash(Sha256::digest(&self.0).into())
    }
}

impl fmt::Display for IdentityHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountUuid, ConversationKey, Generation};

    fn lead_12() -> SendPayload {
        SendPayload {
            to: vec!["orders@supplier.example.org".into()],
            cc: vec![],
            subject: Some("Seed potatoes".into()),
            label: Some("suppliers".into()),
            body: "We would like 40 sacks.".into(),
            reply_to: None,
        }
    }

    #[test]
    fn a_reply_is_identified_by_its_trimmed_text() {
        assert_eq!(
            Identity::reply("Thanks, confirmed.\n"),
            Identity::reply("  Thanks, confirmed.")
        );
        assert_ne!(
            Identity::reply("Thanks, confirmed."),
            Identity::reply("Thanks")
        );
    }

    #[test]
    fn a_send_is_its_payload_and_nothing_else() {
        // §FS-interfaces.4.1: the same key with any part changed is refused, naming it.
        let a = lead_12();
        assert_eq!(Identity::send(&a), Identity::send(&a.clone()));
        let mut b = a.clone();
        b.body = "We would like 50 sacks.".into();
        assert_eq!(a.first_difference(&b), Some(PayloadPart::Body));
        assert_ne!(Identity::send(&a).hash(), Identity::send(&b).hash());
        assert_eq!(PayloadPart::Body.to_string(), "a different body");
        let mut c = a.clone();
        c.label = None;
        assert_eq!(a.first_difference(&c), Some(PayloadPart::Label));
        let mut d = a.clone();
        d.reply_to = Some(ReplyDescriptor::new(
            AccountUuid::new_random(),
            ConversationKey(17),
            Generation(3),
        ));
        assert_eq!(a.first_difference(&d), Some(PayloadPart::ReplyTarget));
        assert_eq!(a.first_difference(&a), None);
    }

    #[test]
    fn fields_cannot_run_into_each_other() {
        let mut a = lead_12();
        a.subject = Some("ab".into());
        a.label = Some("c".into());
        let mut b = lead_12();
        b.subject = Some("a".into());
        b.label = Some("bc".into());
        assert_ne!(Identity::send(&a), Identity::send(&b));
    }

    #[test]
    fn the_hash_prints_as_hex() {
        let h = Identity::reply("x").hash().to_string();
        assert_eq!(h.len(), 64);
        assert!(
            h.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
    }
}
