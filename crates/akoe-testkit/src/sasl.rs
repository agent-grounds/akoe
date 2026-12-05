//! The SASL exchanges the peers accept: `PLAIN`, `LOGIN` and `XOAUTH2`, as
//! an app password or an OAuth grant authenticates a mail connection
//! (§FS-privacy.1, §AR-networks.4).

/// Decodes standard base64, ignoring padding; `None` if it is not base64.
pub(crate) fn decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for &c in input {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Encodes standard base64 with padding.
pub(crate) fn encode(input: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Whether a decoded SASL response proves `user` with `secret` under
/// `mechanism`: `PLAIN` carries `authzid\0user\0password`, `XOAUTH2` carries
/// `user=<u>\x01auth=Bearer <token>\x01\x01`.
pub(crate) fn proves(mechanism: &str, response: &[u8], user: &str, secret: &str) -> bool {
    match mechanism.to_ascii_uppercase().as_str() {
        "PLAIN" => {
            let mut parts = response.split(|b| *b == 0);
            let _authzid = parts.next();
            parts.next() == Some(user.as_bytes())
                && parts.next() == Some(secret.as_bytes())
                && parts.next().is_none()
        }
        "XOAUTH2" => {
            let expected = format!("user={user}\x01auth=Bearer {secret}\x01\x01");
            response == expected.as_bytes()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips() {
        for s in ["", "a", "ab", "abc", "\0ana@example.org\0app-password"] {
            assert_eq!(
                decode(encode(s.as_bytes()).as_bytes()).unwrap(),
                s.as_bytes()
            );
        }
        assert_eq!(encode(b"Man"), "TWFu");
        assert_eq!(decode(b"TWE="), Some(b"Ma".to_vec()));
        assert_eq!(decode(b"not base64!"), None);
    }

    #[test]
    fn plain_and_xoauth2_prove_the_secret() {
        assert!(proves("PLAIN", b"\0ana\0pw", "ana", "pw"));
        assert!(!proves("PLAIN", b"\0ana\0nope", "ana", "pw"));
        assert!(proves(
            "xoauth2",
            b"user=ana\x01auth=Bearer tok\x01\x01",
            "ana",
            "tok"
        ));
        assert!(!proves("CRAM-MD5", b"", "ana", "pw"));
    }
}
