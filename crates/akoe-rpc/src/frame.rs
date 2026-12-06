//! One JSON object and a newline each way, then both sides close
//! (§AR-rpc.1, §AR-rpc.4).
//!
//! A request is `{"v": 1, "method": …, …fields}`. An answer is `{"ok": …}` or
//! `{"error": …}`. `pair` alone writes `{"progress": …}` lines before its
//! answer, and the client writes `{"answer": …}` lines back to its prompts. The
//! version is read before the method, so a request of an unknown `v` is
//! answered with the versions `akoed` speaks whatever else it holds.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::RpcError;
use crate::request::Request;

/// The protocol version this release speaks.
pub const PROTOCOL_VERSION: u32 = 1;

/// Every version this release's `akoed` answers (§AR-rpc.4).
pub const SUPPORTED_VERSIONS: &[u32] = &[PROTOCOL_VERSION];

/// The longest line either side reads; a `send` body is the largest request.
pub const MAX_LINE_BYTES: u64 = 64 * 1024 * 1024;

/// An answer as it travels: `{"ok": …}` or `{"error": …}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer<T> {
    /// Done, with the method's answer.
    Ok(T),
    /// An error.
    Error(RpcError),
}

impl<T> From<Result<T, RpcError>> for Answer<T> {
    fn from(r: Result<T, RpcError>) -> Self {
        match r {
            Ok(t) => Answer::Ok(t),
            Err(e) => Answer::Error(e),
        }
    }
}

impl<T> From<Answer<T>> for Result<T, RpcError> {
    fn from(a: Answer<T>) -> Self {
        match a {
            Answer::Ok(t) => Ok(t),
            Answer::Error(e) => Err(e),
        }
    }
}

/// A line of a streaming method: progress, or the final answer
/// (§AR-rpc.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamLine<P, T> {
    /// A progress object, before the answer.
    Progress(P),
    /// The final answer.
    Ok(T),
    /// The final error.
    Error(RpcError),
}

/// A client's line back to a streaming method's prompt: `{"answer": …}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientLine<R> {
    /// The person's answer to the last prompt.
    Answer(R),
}

#[derive(Serialize)]
struct Envelope<'a> {
    v: u32,
    #[serde(flatten)]
    request: &'a Request,
}

/// The request line, newline included.
pub fn encode_request(request: &Request) -> String {
    line(&Envelope {
        v: PROTOCOL_VERSION,
        request,
    })
}

/// Reads a request line as `akoed` does: the version first, then the method
/// and its fields. A request it cannot read is answered `internal`, naming
/// the versions it speaks where the version is the trouble.
pub fn decode_request(line: &str) -> Result<Request, RpcError> {
    let mut value: serde_json::Value = serde_json::from_str(line.trim_end())
        .map_err(|e| RpcError::internal(format!("the request is not one JSON object: {e}")))?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| RpcError::internal("the request is not one JSON object"))?;
    let v = object.remove("v").and_then(|v| v.as_u64());
    if !v.is_some_and(|v| SUPPORTED_VERSIONS.iter().any(|s| u64::from(*s) == v)) {
        let mut e = RpcError::internal(format!(
            "protocol version {} is not spoken here; akoed speaks {}",
            v.map_or_else(|| "missing".to_owned(), |v| v.to_string()),
            SUPPORTED_VERSIONS
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ));
        e.versions = Some(SUPPORTED_VERSIONS.to_vec());
        return Err(e);
    }
    serde_json::from_value(value)
        .map_err(|e| RpcError::internal(format!("the request cannot be read: {e}")))
}

/// Whether `line` is longer than either side reads of one line: it and its
/// newline, ended or not, must fit in [`MAX_LINE_BYTES`] (§AR-rpc.3.2).
pub fn runs_past(line: &[u8]) -> bool {
    let unended = line.last() != Some(&b'\n');
    line.len() as u64 + u64::from(unended) > MAX_LINE_BYTES
}

/// What a request that does not fit the frame is answered, by `akoed` or by
/// the client that would have written it (§AR-rpc.3.3).
pub fn request_runs_past() -> RpcError {
    RpcError::internal(format!("the request runs past {MAX_LINE_BYTES} bytes"))
}

/// Reads a request line as `akoed` takes it off the socket: as bytes, then as
/// UTF-8, then as [`decode_request`] does. The limit is checked first, so a
/// line it cuts inside a character still says it runs past (§AR-rpc.3.3).
pub fn decode_request_line(line: &[u8]) -> Result<Request, RpcError> {
    if runs_past(line) {
        return Err(request_runs_past());
    }
    let text = std::str::from_utf8(line)
        .map_err(|e| RpcError::internal(format!("the request is not UTF-8: {e}")))?;
    decode_request(text)
}

/// An answer line, newline included.
pub fn encode_answer<T: Serialize>(answer: &Answer<T>) -> String {
    line(answer)
}

/// Reads an answer line as a client does.
pub fn decode_answer<T: DeserializeOwned>(line: &str) -> Result<Answer<T>, serde_json::Error> {
    serde_json::from_str(line.trim_end())
}

/// Any value as one JSON line, newline included.
pub fn line<T: Serialize + ?Sized>(value: &T) -> String {
    // Serializing these types cannot fail: every map key is a string.
    let mut s = serde_json::to_string(value).expect("protocol types serialize");
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::{OperationRef, OperationRequest};
    use crate::views::Done;

    #[test]
    fn the_operation_example_is_framed_as_the_spec_writes_it() {
        // §AR-rpc.1's example.
        let r = Request::Operation(OperationRequest {
            account: "mail-me".parse().unwrap(),
            which: OperationRef::Number(akoe_model::OperationNumber(41)),
        });
        let l = encode_request(&r);
        assert_eq!(
            l,
            "{\"v\":1,\"method\":\"operation\",\"account\":\"mail-me\",\"number\":41}\n"
        );
        assert_eq!(decode_request(&l).unwrap(), r);
    }

    #[test]
    fn an_unknown_version_names_the_versions_spoken() {
        // §AR-rpc.4: a half-done upgrade is answered, not guessed at.
        let e = decode_request("{\"v\":2,\"method\":\"status\"}").unwrap_err();
        assert_eq!(e.code, crate::ErrorCode::Internal);
        assert_eq!(e.versions, Some(vec![1]));
        assert!(e.message.contains("akoed speaks 1"));
        let missing = decode_request("{\"method\":\"status\"}").unwrap_err();
        assert!(missing.message.contains("version missing"));
        assert!(decode_request("{\"v\":1,\"method\":\"nonesuch\"}").is_err());
        assert!(decode_request("[1]").is_err());
    }

    #[test]
    fn a_request_line_is_read_as_bytes_and_only_then_as_utf8() {
        // §AR-rpc.3.3: a request that is not UTF-8 is answered `internal`, naming it.
        let e = decode_request_line(b"{\"v\":1,\"method\":\"status\",\"x\":\"\xff\xfe\"}\n")
            .unwrap_err();
        assert_eq!(e.code, crate::ErrorCode::Internal);
        assert!(e.message.starts_with("the request is not UTF-8: "), "{e:?}");
        let status = decode_request_line(b"{\"v\":1,\"method\":\"status\"}\n").unwrap();
        assert_eq!(status.method(), crate::Method::Status);
    }

    #[test]
    fn a_request_the_frame_s_limit_cuts_inside_a_character_runs_past_it() {
        // §AR-rpc.3.3: the limit is checked before the line is decoded.
        let mut line = b"{\"v\":1,\"method\":\"send\",\"body\":\"".to_vec();
        while (line.len() as u64) < MAX_LINE_BYTES {
            line.extend_from_slice("\u{0436}".as_bytes());
        }
        line.truncate(MAX_LINE_BYTES as usize);
        assert!(
            std::str::from_utf8(&line).is_err(),
            "the cut falls inside a character"
        );
        let e = decode_request_line(&line).unwrap_err();
        assert_eq!(e.code, crate::ErrorCode::Internal);
        assert_eq!(e.message, "the request runs past 67108864 bytes");
    }

    #[test]
    fn a_line_and_its_newline_fit_the_frame_or_run_past_it() {
        // §AR-rpc.3.2: 64 MiB is the most either side reads of one line, newline and all.
        let max = MAX_LINE_BYTES as usize;
        let ended = |len: usize| [vec![b'x'; len - 1], vec![b'\n']].concat();
        assert!(!runs_past(&ended(max)));
        assert!(runs_past(&ended(max + 1)));
        assert!(runs_past(&vec![b'x'; max]), "unended at the limit");
        assert!(
            !runs_past(&vec![b'x'; max - 1]),
            "cut off, yet a newline would fit"
        );
    }

    #[test]
    fn answers_are_ok_or_error() {
        let ok: Answer<Done> = Answer::Ok(Done {});
        assert_eq!(encode_answer(&ok), "{\"ok\":{}}\n");
        let err: Answer<Done> = Answer::Error(RpcError::internal("defect"));
        let l = encode_answer(&err);
        assert_eq!(
            l,
            "{\"error\":{\"code\":\"internal\",\"message\":\"defect\",\"operation\":null}}\n"
        );
        assert_eq!(decode_answer::<Done>(&l).unwrap(), err);
    }
}
