//! Akoe keeps content out of its log and the repository holds nothing
//! personal (§FS-privacy.2.3, §FS-privacy.3): [`log`] plays a session and
//! scans `akoed`'s whole log for its fixtures; [`repository`] scans every
//! file the repository holds for an address or a number that does not look
//! synthetic.

mod log;
mod repository;

/// What a session's fixtures say, by kind, none of which may reach a log
/// (§FS-privacy.2.3).
pub struct Fixture {
    /// Every message's and send's words: each word of four letters or more is
    /// looked for alone, and the whole text too.
    pub words: Vec<&'static str>,
    /// Every subject.
    pub subjects: Vec<&'static str>,
    /// Every address.
    pub addresses: Vec<&'static str>,
    /// Every phone number, in each form it was written.
    pub numbers: Vec<&'static str>,
    /// Every contact's and group's name, looked for as a whole word.
    pub names: Vec<&'static str>,
    /// Every network id: message, chat, group and room ids.
    pub ids: Vec<&'static str>,
    /// Tokens, caller keys and labels.
    pub secrets: Vec<&'static str>,
}

impl Fixture {
    /// Fails naming every fixture `log` carries, and the line it is on.
    pub fn assert_absent(&self, log: &str) {
        let tokens: Vec<(usize, String)> = log
            .lines()
            .enumerate()
            .flat_map(|(n, line)| words(line).into_iter().map(move |w| (n, w)))
            .collect();
        let mut hits = Vec::new();
        let substrings = self
            .words
            .iter()
            .chain(&self.subjects)
            .chain(&self.addresses)
            .chain(&self.numbers)
            .chain(&self.ids)
            .chain(&self.secrets)
            .chain(&["example.org", "example.com", "whatsapp.net", "@"]);
        for needle in substrings {
            for (n, line) in log.lines().enumerate() {
                if line.contains(needle) {
                    hits.push(format!("{needle:?} on line {}: {line}", n + 1));
                }
            }
        }
        let long_words = self
            .words
            .iter()
            .chain(&self.subjects)
            .flat_map(|t| words(t))
            .filter(|w| w.chars().count() >= 4)
            .map(|w| w.to_lowercase());
        for word in long_words {
            for (n, token) in &tokens {
                if token.to_lowercase() == word {
                    hits.push(format!("the word {word:?} on line {}", n + 1));
                }
            }
        }
        for name in &self.names {
            for (n, token) in &tokens {
                if token == name {
                    hits.push(format!("the name {name:?} on line {}", n + 1));
                }
            }
        }
        assert!(
            hits.is_empty(),
            "the log carries content:\n{}\n--- the log:\n{log}",
            hits.join("\n")
        );
    }
}

/// The runs of letters and digits in `text`.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}
