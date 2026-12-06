//! How `akoe` says what happened: the answer as JSON on stdout, and an error
//! as one line on stderr with the exit the protocol gives it (§AR-rpc.3,
//! §FS-interfaces.4).
//!
//! The exit is always `akoe-rpc`'s, so the client holds no rule of its own. A
//! refusal prints `<account>: refused: <diagnosis>`; a client that cannot
//! connect exits 69 naming the socket; one the socket's permissions refused is
//! told to run the same command as `sudo -u akoe` (§AR-overview.2).

use std::borrow::Cow;
use std::fmt;
use std::io::{self, Write};

use serde::Serialize;

use akoe_model::AccountName;
use akoe_model::diagnosis::refused_line;
use akoe_rpc::{ClientError, ErrorCode};

/// Who a line names: the command's account, or `akoe` when it names none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    /// The account the command was about.
    Account(AccountName),
    /// The command names no account.
    Akoe,
}

impl fmt::Display for Who {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Who::Account(a) => a.fmt(f),
            Who::Akoe => f.write_str("akoe"),
        }
    }
}

/// How an answer is printed: one line for a program, indented for a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// One JSON line, as programs read it (§FS-interfaces.4).
    Line,
    /// Indented JSON, as a person reads or pastes it (§FS-interfaces.7).
    Pretty,
}

/// Writes `value` as JSON in `style`, newline included.
pub fn print_json<T: Serialize>(out: &mut dyn Write, value: &T, style: Style) -> io::Result<()> {
    let text = match style {
        Style::Line => serde_json::to_string(value),
        Style::Pretty => serde_json::to_string_pretty(value),
    }
    .map_err(io::Error::other)?;
    writeln!(out, "{text}")
}

/// The stderr line for an error, without its newline, and the exit code.
/// `command` is the command as typed, for the `sudo -u akoe` hint.
pub fn error_line(who: &Who, e: &ClientError, command: &str) -> (String, u8) {
    let text = match e {
        ClientError::Unreachable { path, source } => {
            format!("akoe: {}: {}", path.display(), os_words(source))
        }
        ClientError::Denied { path } => format!(
            "akoe: {}: permission denied; run it as sudo -u akoe {command}",
            path.display()
        ),
        ClientError::Io(_) | ClientError::Malformed(_) => format!("akoe: {e}"),
        ClientError::Rpc(rpc) => match rpc.code {
            ErrorCode::Refused => refused_line_for(who, &rpc.message),
            ErrorCode::Rejected => format!("{who}: rejected: {}", rpc.message),
            ErrorCode::Failed => format!("{who}: failed: {}", rpc.message),
            ErrorCode::WrongSocket => format!("akoe: {}", rpc.message),
            ErrorCode::CannotVouch
            | ErrorCode::Unavailable
            | ErrorCode::NotFound
            | ErrorCode::Internal => {
                format!("{who}: {}", rpc.message)
            }
        },
    };
    (text, e.exit_code())
}

/// `text` as the one line stderr carries (§FS-interfaces.4.5): a line break
/// is written `\n`, and any other control character escaped, such as `\t` or
/// `\u{1b}`, so words a diagnosis quotes end no line and reach no terminal.
pub fn one_line(text: &str) -> Cow<'_, str> {
    if !text.chars().any(char::is_control) {
        return Cow::Borrowed(text);
    }
    let mut line = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' && chars.peek() == Some(&'\n') {
            continue;
        }
        if c.is_control() {
            line.extend(c.escape_debug());
        } else {
            line.push(c);
        }
    }
    Cow::Owned(line)
}

fn refused_line_for(who: &Who, message: &str) -> String {
    match who {
        Who::Account(a) => refused_line(a, message),
        Who::Akoe => format!("akoe: refused: {message}"),
    }
}

/// An OS error in the words a shell prints, such as `no such file or
/// directory`, without Rust's `(os error 2)`.
fn os_words(e: &io::Error) -> String {
    let text = e.to_string();
    let text = match text.find(" (os error ") {
        Some(at) => &text[..at],
        None => &text,
    };
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The command as a shell would take it back: `akoe` and each argument,
/// quoted where a shell would split or expand it.
pub fn command_line(args: &[String]) -> String {
    std::iter::once("akoe".to_owned())
        .chain(args.iter().map(|a| quote(a)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote(arg: &str) -> String {
    let plain = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@%+=,~".contains(c));
    if plain {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akoe_model::diagnosis::Refusal;
    use akoe_rpc::RpcError;
    use std::path::PathBuf;

    #[test]
    fn a_refusal_names_the_account_and_exits_2() {
        // §AR-rpc.3's example.
        let e = ClientError::Rpc(RpcError::new(
            ErrorCode::Refused,
            "key lead-12-outreach-1 is operation 41 with a different body",
        ));
        let who = Who::Account("mail-sourcing".parse().unwrap());
        assert_eq!(
            error_line(&who, &e, ""),
            (
                "mail-sourcing: refused: key lead-12-outreach-1 is operation 41 with a different \
                 body"
                    .to_owned(),
                2
            )
        );
        let lease = ClientError::Rpc(RpcError::refusal(&Refusal::CannotVouchNewest));
        assert_eq!(error_line(&who, &lease, "").1, 4);
    }

    #[test]
    fn a_missing_socket_and_a_refused_one_say_what_to_do() {
        // §AR-overview.2's example: the sandbox hides /run/akoe.
        let e = ClientError::Unreachable {
            path: PathBuf::from("/run/akoe/send.sock"),
            source: io::Error::from_raw_os_error(2),
        };
        assert_eq!(
            error_line(&Who::Akoe, &e, "akoe send"),
            (
                "akoe: /run/akoe/send.sock: no such file or directory".to_owned(),
                69
            )
        );
        let denied = ClientError::Denied {
            path: PathBuf::from("/run/akoe/admin.sock"),
        };
        let typed = command_line(&["retire".into(), "mail-me:k1".into()]);
        assert_eq!(
            error_line(&Who::Akoe, &denied, &typed).0,
            "akoe: /run/akoe/admin.sock: permission denied; run it as sudo -u akoe akoe retire \
             mail-me:k1"
        );
    }

    #[test]
    fn a_line_escapes_every_control_character_and_keeps_the_rest() {
        // §FS-interfaces.4.5: one line, and no escape sequence reaches a terminal.
        assert!(matches!(one_line("\"€1,000\" C:\\x"), Cow::Borrowed(_)));
        assert_eq!(
            one_line("a\r\nb\nc\rd\te\x1b]0;x\x07\u{85}\0"),
            r"a\nb\nc\rd\te\u{1b}]0;x\u{7}\u{85}\0"
        );
    }

    #[test]
    fn arguments_are_quoted_where_a_shell_would_split_them() {
        assert_eq!(
            command_line(&["send".into(), "--subject".into(), "Bo's order".into()]),
            r"akoe send --subject 'Bo'\''s order'"
        );
        assert_eq!(command_line(&[String::new()]), "akoe ''");
    }
}
