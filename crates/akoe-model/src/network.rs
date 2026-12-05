//! The networks an account can be on, and the shape each is reached in
//! (§AR-networks.1).
//!
//! Mail, Slack, Discord and Matrix keep history Akoe reads at refresh; WhatsApp
//! and Signal do not, so Akoe keeps their session (§FS-record.3.1).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::ParseError;

/// A network an account is on (§DA-network-libraries.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    /// Generic IMAP and SMTP mail, Gmail included.
    Mail,
    /// WhatsApp, through a linked device.
    WhatsApp,
    /// Signal, through signal-cli.
    Signal,
    /// Slack.
    Slack,
    /// Discord.
    Discord,
    /// Matrix.
    Matrix,
}

/// How an adapter vouches for its account (§AR-networks.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// Reads the network's history; a read that completes now vouches.
    Reader,
    /// Keeps a live session; a lease from that session vouches.
    Keeper,
}

impl Network {
    /// Every network, in a fixed order.
    pub const ALL: [Network; 6] = [
        Network::Mail,
        Network::WhatsApp,
        Network::Signal,
        Network::Slack,
        Network::Discord,
        Network::Matrix,
    ];

    /// Whether the account is read or kept (§AR-networks.1).
    pub fn shape(self) -> Shape {
        match self {
            Network::WhatsApp | Network::Signal => Shape::Keeper,
            _ => Shape::Reader,
        }
    }

    /// The word configuration and diagnostics name the network by.
    pub fn as_str(self) -> &'static str {
        match self {
            Network::Mail => "mail",
            Network::WhatsApp => "whatsapp",
            Network::Signal => "signal",
            Network::Slack => "slack",
            Network::Discord => "discord",
            Network::Matrix => "matrix",
        }
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Network {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        Network::ALL
            .into_iter()
            .find(|n| n.as_str() == s)
            .ok_or_else(|| ParseError::new("network", s, "not a network Akoe reaches"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keepers_are_whatsapp_and_signal() {
        let keepers: Vec<_> = Network::ALL
            .into_iter()
            .filter(|n| n.shape() == Shape::Keeper)
            .collect();
        assert_eq!(keepers, [Network::WhatsApp, Network::Signal]);
    }

    #[test]
    fn names_round_trip() {
        for n in Network::ALL {
            assert_eq!(n.to_string().parse::<Network>().unwrap(), n);
            let json = serde_json::to_string(&n).unwrap();
            assert_eq!(json, format!("\"{n}\""));
        }
    }
}
