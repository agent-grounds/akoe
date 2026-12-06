//! The repository holds nothing personal: every file it holds is scanned for
//! mail addresses and phone numbers, and each one found must be synthetic,
//! an address under example.org, example.com or example.net, a number of the
//! form +1 555 01xx (§FS-privacy.3, §FS-privacy.3.1).
//!
//! The files are the ones git tracks or would track; a tree with no git is
//! walked, leaving out `target/` and hidden directories. Every file is read
//! as bytes and scanned whatever its encoding: an address and a number are
//! ASCII, so a Latin-1 fixture or a binary one is scanned as surely as a
//! UTF-8 one. A chat id that carries a number, such as a WhatsApp JID, is
//! held to the number's rule, and a group id must be one of the made-up forms.
//! Names, messages and sessions cannot be told from code by a scan; review
//! keeps those out.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Domains whose addresses are synthetic (RFC 2606), with their subdomains.
const SYNTHETIC_DOMAINS: [&str; 3] = ["example.org", "example.com", "example.net"];

/// Chat networks whose ids are a phone number at a domain of the network's.
const NUMBER_DOMAINS: [&str; 2] = ["s.whatsapp.net", "c.us"];

/// Every file the repository holds, relative to its root.
fn files(root: &Path) -> Vec<PathBuf> {
    let listed = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root)
        .output();
    match listed {
        Ok(out) if out.status.success() => out
            .stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(String::from_utf8_lossy(p).into_owned()))
            .filter(|p| root.join(p).is_file())
            .collect(),
        _ => walk(root, root),
    }
}

fn walk(root: &Path, dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.') && name != "target" {
                found.extend(walk(root, &path));
            }
        } else if let (true, Ok(rel)) = (path.is_file(), path.strip_prefix(root)) {
            found.push(rel.to_owned());
        }
    }
    found
}

/// Every mail address in `text`: a local part, `@`, and a domain with a dot.
fn addresses(text: &str) -> Vec<(String, String)> {
    let local_char = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
    let domain_char = |c: char| c.is_ascii_alphanumeric() || ".-".contains(c);
    let mut found = Vec::new();
    for (at, _) in text.match_indices('@') {
        let local: String = text[..at]
            .chars()
            .rev()
            .take_while(|c| local_char(*c))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let domain: String = text[at + 1..]
            .chars()
            .take_while(|c| domain_char(*c))
            .collect();
        let domain = domain.trim_end_matches(['.', '-']).to_lowercase();
        let tld = domain.rsplit('.').next().unwrap_or("");
        let shaped =
            domain.contains('.') && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic());
        if !local.is_empty() && shaped {
            found.push((local, domain));
        }
    }
    found
}

/// Every phone number in `text`: a `+` and a digit, then digits, spaces and
/// hyphens, eight digits or more.
fn numbers(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (plus, _) in text.match_indices('+') {
        let rest = &text[plus + 1..];
        if !rest.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let digits: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == ' ' || *c == '-')
            .filter(char::is_ascii_digit)
            .collect();
        if digits.len() >= 8 {
            found.push(digits);
        }
    }
    found
}

/// Whether a number's digits are of the form +1 555 01xx, the one form the
/// fixtures use.
fn synthetic_number(digits: &str) -> bool {
    digits.len() == 8 && digits.starts_with("155501")
}

/// Whether a WhatsApp group id is one the fixtures make up: `120363` and ten
/// digits whose first eight are zeros, the older form, a synthetic creator's
/// number, a hyphen and a time, or a placeholder holding no digit, `G@g.us`.
fn synthetic_group(local: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if !local.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    let made_up = local.len() == 18 && digits(local) && local.starts_with("1203630000000000");
    let older = local
        .split_once('-')
        .is_some_and(|(n, t)| digits(n) && synthetic_number(n) && digits(t));
    made_up || older
}

/// What in `text` is not synthetic, each named.
fn personal(text: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for (local, domain) in addresses(text) {
        let synthetic = SYNTHETIC_DOMAINS
            .iter()
            .any(|d| domain == *d || domain.ends_with(&format!(".{d}")));
        let number_id = NUMBER_DOMAINS.contains(&domain.as_str());
        let ok = if number_id {
            local.chars().all(|c| c.is_ascii_digit()) && synthetic_number(&local)
        } else if domain == "g.us" {
            synthetic_group(&local)
        } else {
            synthetic
        };
        if !ok {
            bad.push(format!("the address {local}@{domain}"));
        }
    }
    for digits in numbers(text) {
        if !synthetic_number(&digits) {
            bad.push(format!("the number +{digits}"));
        }
    }
    bad
}

/// The text the scan reads from a file's bytes: UTF-8 where it is, and every
/// other byte replaced, so the ASCII an address or a number is made of stays.
fn scanned(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(bytes)
}

#[test]
fn the_scan_tells_a_synthetic_address_or_number_from_a_real_looking_one() {
    // §FS-privacy.3.1: the scan itself, on examples built at run time so the file holds none.
    let at = '@';
    let real = [
        format!("Write to ana{at}mail.test.io today"),
        format!("Call +1-{}-555-0142", 212),
        format!("group 1203634{}{at}g.us", "21987654321"),
        format!("Signal +{} 20 7946 0958", 44),
        format!("chat 4479460{}{at}s.whatsapp.net", "958"),
    ];
    for text in &real {
        assert_eq!(personal(text).len(), 1, "{text}: {:?}", personal(text));
    }
    let synthetic = [
        format!("orders{at}supplier.example.org and bo{at}example.com"),
        "+1 555 0151, +15550142 and +1-555-0199".to_owned(),
        format!("15550142{at}s.whatsapp.net in 120363000000000010{at}g.us"),
        format!("an older group, 15550100-1733390000{at}g.us"),
        "version 0.23.1-dev+0aebde9806, offset +0000, n+1".to_owned(),
    ];
    for text in &synthetic {
        assert_eq!(personal(text), Vec::<String>::new(), "{text}");
    }
    // §FS-privacy.3.1: a fixture in ISO-8859-1, `Grüße` and a real address, is scanned too.
    let mut latin1 = b"Gr\xfc\xdfe from ana".to_vec();
    latin1.push(b'@');
    latin1.extend_from_slice(b"realmail.example-isp.com");
    assert!(
        std::str::from_utf8(&latin1).is_err(),
        "the fixture is not UTF-8"
    );
    let found = personal(&scanned(&latin1));
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn the_repository_holds_no_address_or_number_that_is_not_synthetic() {
    // §FS-privacy.3.1: every file, whatever its encoding; only what 3.1 accepts.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = files(root);
    assert!(
        files.iter().any(|f| f.ends_with("Cargo.toml")),
        "the scan found the repository: {files:?}"
    );
    let mut found = Vec::new();
    for file in &files {
        let bytes = std::fs::read(root.join(file))
            .unwrap_or_else(|e| panic!("{}: cannot read: {e}", file.display()));
        for (n, line) in scanned(&bytes).lines().enumerate() {
            for what in personal(line) {
                found.push(format!("{}:{}: {what}", file.display(), n + 1));
            }
        }
    }
    assert!(found.is_empty(), "not synthetic:\n{}", found.join("\n"));
}
