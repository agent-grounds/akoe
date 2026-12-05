//! A room, spelled by the one fixed grammar every account writes byte for byte
//! the same (§FS-names.3.1, §AR-networks.7).
//!
//! Each part is the network's id, in NFC; `%`, `/`, U+0000 to U+0020 and U+007F
//! are written as `%` and two upper-case hex digits per UTF-8 byte, and every
//! other character as it is, so no part holds a `/`. The mail address is lower
//! case; every other id keeps the network's case. Parsing refuses any string
//! that would not print back identically, so no second spelling of a venue
//! can enter (§FS-names.3.1).

use std::fmt;
use std::str::FromStr;

use unicode_normalization::UnicodeNormalization;

use crate::error::ParseError;

/// A venue: a group, channel, group DM or mail label room. A direct
/// conversation has none (§FS-names.3.2).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Room {
    /// `mail:<address>/label/<label>`, set by the first labelled operation
    /// (§FS-names.3.3).
    Mail {
        /// The account's address, lower case.
        address: String,
        /// The label as `--label` gave it.
        label: String,
    },
    /// `whatsapp:<group JID>`, the JID being `<id>@g.us`.
    WhatsApp {
        /// The group's JID.
        group: String,
    },
    /// `signal:group:<group id>`, as signal-cli reports it.
    Signal {
        /// The group id; its base64 `/` is written `%2F`.
        group: String,
    },
    /// `slack:<team id>/<channel id>`, the team being the one that hosts the
    /// conversation, never the reading account's own.
    Slack {
        /// The hosting team's id.
        team: String,
        /// The channel's or group DM's id; for a thread, its parent's.
        channel: String,
    },
    /// `discord:<guild id>/<channel id>`; a thread is in its parent's room.
    Discord {
        /// The guild id.
        guild: String,
        /// The channel id; for a thread, its `parent_id`.
        channel: String,
    },
    /// `matrix:<room id>`, never an alias; a thread is in its room's room.
    Matrix {
        /// The room id, `!<opaque>:<server>`.
        room: String,
    },
}

/// Writes one part in canonical form: NFC, then the reserved characters escaped.
fn escape(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for c in part.nfc() {
        let u = c as u32;
        if c == '%' || c == '/' || u <= 0x20 || u == 0x7f {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Reads one escaped part back.
fn unescape(part: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(part.len());
    let mut it = part.bytes();
    while let Some(b) = it.next() {
        if b == b'%' {
            let hi = (it.next()? as char).to_digit(16)?;
            let lo = (it.next()? as char).to_digit(16)?;
            bytes.push((hi * 16 + lo) as u8);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).ok()
}

impl Room {
    /// The mail label room of `address` and `label`, whatever case the address
    /// was given in (§FS-names.3.3).
    pub fn mail_label(address: &str, label: &str) -> Self {
        Room::Mail {
            address: address.to_lowercase(),
            label: label.to_owned(),
        }
    }

    /// The network word the room starts with.
    pub fn scheme(&self) -> &'static str {
        match self {
            Room::Mail { .. } => "mail",
            Room::WhatsApp { .. } => "whatsapp",
            Room::Signal { .. } => "signal",
            Room::Slack { .. } => "slack",
            Room::Discord { .. } => "discord",
            Room::Matrix { .. } => "matrix",
        }
    }
}

impl fmt::Display for Room {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Room::Mail { address, label } => write!(
                f,
                "mail:{}/label/{}",
                escape(&address.to_lowercase()),
                escape(label)
            ),
            Room::WhatsApp { group } => write!(f, "whatsapp:{}", escape(group)),
            Room::Signal { group } => write!(f, "signal:group:{}", escape(group)),
            Room::Slack { team, channel } => {
                write!(f, "slack:{}/{}", escape(team), escape(channel))
            }
            Room::Discord { guild, channel } => {
                write!(f, "discord:{}/{}", escape(guild), escape(channel))
            }
            Room::Matrix { room } => write!(f, "matrix:{}", escape(room)),
        }
    }
}

impl FromStr for Room {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let err = |why: &str| ParseError::new("room", s, why);
        let part = |p: &str| -> Result<String, ParseError> {
            if p.is_empty() {
                return Err(err("an empty part"));
            }
            unescape(p).ok_or_else(|| err("a bad % escape"))
        };
        let (scheme, rest) = s.split_once(':').ok_or_else(|| err("no network"))?;
        let room = match scheme {
            "mail" => {
                let mut it = rest.split('/');
                let (Some(a), Some("label"), Some(l), None) =
                    (it.next(), it.next(), it.next(), it.next())
                else {
                    return Err(err("not <address>/label/<label>"));
                };
                Room::Mail {
                    address: part(a)?,
                    label: part(l)?,
                }
            }
            "whatsapp" => Room::WhatsApp { group: part(rest)? },
            "signal" => {
                let g = rest
                    .strip_prefix("group:")
                    .ok_or_else(|| err("not signal:group:"))?;
                Room::Signal { group: part(g)? }
            }
            "slack" | "discord" => {
                let (a, b) = rest.split_once('/').ok_or_else(|| err("no /"))?;
                let (a, b) = (part(a)?, part(b)?);
                if scheme == "slack" {
                    Room::Slack {
                        team: a,
                        channel: b,
                    }
                } else {
                    Room::Discord {
                        guild: a,
                        channel: b,
                    }
                }
            }
            "matrix" => Room::Matrix { room: part(rest)? },
            _ => return Err(err("an unknown network")),
        };
        if room.to_string() != s {
            return Err(err("not in canonical form"));
        }
        Ok(room)
    }
}

crate::serde_via_str!(Room);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_specs_examples_spell_as_given() {
        // §AR-networks.7's example: case folded, `/` escaped, é kept.
        let r = Room::mail_label("Sourcing@Example.org", "Suppliers/Café");
        assert_eq!(
            r.to_string(),
            "mail:sourcing@example.org/label/Suppliers%2FCafé"
        );
        // §FS-names.3.3, §FS-names.3.1, §FS-names.3.2 and §AR-networks.7.
        let cases = [
            Room::mail_label("sourcing@example.org", "suppliers"),
            Room::WhatsApp {
                group: "G@g.us".into(),
            },
            Room::Slack {
                team: "T024BE7LD".into(),
                channel: "C0123ABCD".into(),
            },
            Room::Slack {
                team: "T024BE7LD".into(),
                channel: "G0456EFGH".into(),
            },
            Room::Discord {
                guild: "7".into(),
                channel: "42".into(),
            },
            Room::Matrix {
                room: "!opaque:example.org".into(),
            },
        ];
        let spelled = [
            "mail:sourcing@example.org/label/suppliers",
            "whatsapp:G@g.us",
            "slack:T024BE7LD/C0123ABCD",
            "slack:T024BE7LD/G0456EFGH",
            "discord:7/42",
            "matrix:!opaque:example.org",
        ];
        for (room, s) in cases.iter().zip(spelled) {
            assert_eq!(room.to_string(), s);
            assert_eq!(&s.parse::<Room>().unwrap(), room);
        }
    }

    #[test]
    fn a_signal_group_ids_slash_is_escaped() {
        let r = Room::Signal {
            group: "aB3/x+Y=".into(),
        };
        assert_eq!(r.to_string(), "signal:group:aB3%2Fx+Y=");
        assert_eq!("signal:group:aB3%2Fx+Y=".parse::<Room>().unwrap(), r);
    }

    #[test]
    fn reserved_characters_escape_per_utf8_byte() {
        let r = Room::mail_label("a@example.org", "100% sure\u{7f}");
        assert_eq!(r.to_string(), "mail:a@example.org/label/100%25%20sure%7F");
        let back: Room = r.to_string().parse().unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn text_is_written_in_nfc() {
        // "Café" with a combining acute accent prints as the precomposed é.
        let decomposed = Room::mail_label("a@example.org", "Cafe\u{301}");
        let composed = Room::mail_label("a@example.org", "Caf\u{e9}");
        assert_eq!(decomposed.to_string(), composed.to_string());
        assert!(
            "mail:a@example.org/label/Cafe\u{301}"
                .parse::<Room>()
                .is_err()
        );
    }

    #[test]
    fn a_second_spelling_is_refused() {
        for bad in [
            "mail:Sourcing@example.org/label/x",
            "mail:a@example.org/label/a/b",
            "mail:a@example.org/label/a%2fb",
            "mail:a@example.org/label/",
            "slack:T1",
            "signal:G",
            "irc:#x",
            "discord:7/42/9",
            "whatsapp:%",
            "matrix:a b",
        ] {
            assert!(bad.parse::<Room>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn rooms_travel_as_their_spelling() {
        let r = Room::Discord {
            guild: "7".into(),
            channel: "42".into(),
        };
        assert_eq!(serde_json::to_string(&r).unwrap(), "\"discord:7/42\"");
        let back: Room = serde_json::from_str("\"discord:7/42\"").unwrap();
        assert_eq!(back, r);
    }
}
