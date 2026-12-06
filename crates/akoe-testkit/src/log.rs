//! The command log every scripted peer keeps, so a test counts submissions and
//! asserts that a read changed nothing on the server (§AR-testing.3).

/// One command a peer received, on a numbered connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    /// The connection, numbered from 1 in the order the peer accepted them.
    pub connection: u64,
    /// The command line without its tag, such as `EXAMINE "INBOX"` or
    /// `RCPT TO:<ana@example.org>`; credentials are masked.
    pub line: String,
}

/// Every command a peer received, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandLog(pub Vec<Logged>);

impl CommandLog {
    /// Every line, in order.
    pub fn lines(&self) -> Vec<String> {
        self.0.iter().map(|l| l.line.clone()).collect()
    }

    /// The connections that sent anything, in order.
    pub fn connections(&self) -> Vec<u64> {
        let mut out: Vec<u64> = Vec::new();
        for l in &self.0 {
            if !out.contains(&l.connection) {
                out.push(l.connection);
            }
        }
        out
    }

    /// The lines of one connection.
    pub fn on(&self, connection: u64) -> Vec<String> {
        self.0
            .iter()
            .filter(|l| l.connection == connection)
            .map(|l| l.line.clone())
            .collect()
    }

    /// The lines that start with `prefix`, ignoring case.
    pub fn starting(&self, prefix: &str) -> Vec<String> {
        self.0
            .iter()
            .filter(|l| starts_with_ignore_case(&l.line, prefix))
            .map(|l| l.line.clone())
            .collect()
    }

    /// How many lines start with `prefix`, ignoring case.
    pub fn count(&self, prefix: &str) -> usize {
        self.starting(prefix).len()
    }

    /// The connection of the first line that starts with `prefix`.
    pub fn connection_of(&self, prefix: &str) -> Option<u64> {
        self.0
            .iter()
            .find(|l| starts_with_ignore_case(&l.line, prefix))
            .map(|l| l.connection)
    }
}

pub(crate) fn starts_with_ignore_case(line: &str, prefix: &str) -> bool {
    line.len() >= prefix.len()
        && line.is_char_boundary(prefix.len())
        && line[..prefix.len()].eq_ignore_ascii_case(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_is_read_by_connection_and_prefix() {
        let log = CommandLog(vec![
            Logged {
                connection: 1,
                line: "EXAMINE \"INBOX\"".into(),
            },
            Logged {
                connection: 2,
                line: "SELECT \"INBOX\"".into(),
            },
            Logged {
                connection: 2,
                line: "uid move 4 \"Archive\"".into(),
            },
        ]);
        assert_eq!(log.connections(), vec![1, 2]);
        assert_eq!(log.on(2).len(), 2);
        assert_eq!(log.count("UID MOVE"), 1);
        assert_eq!(log.connection_of("SELECT"), Some(2));
        assert_eq!(log.count("STORE"), 0);
    }
}
