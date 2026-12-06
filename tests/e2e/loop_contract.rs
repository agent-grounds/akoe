//! The ephor contract as the loop exercised it: every request ephor wrote to
//! `akoe-forge` and every answer it read back, held to ephor's forge schema,
//! and every envelope `akoe attention` wrote, held to its answer schema, both
//! vendored from the pinned commit (§FS-interfaces.1.1, §FS-interfaces.3,
//! §FS-interfaces.8).
//!
//! The world's wrappers keep each call as files sharing a stem: `.cmd` the
//! subcommand, `.in` the request, `.out` the answer and `.err` what went to
//! stderr, with `.lost` where the answer never reached ephor; and each
//! envelope as an `.answer`. A stem sorts by when the call began.

use std::fs;
use std::path::Path;

use akoe_testkit::ephor_schema::EphorSchemas;
use serde_json::Value;

/// One call ephor made of `akoe-forge`.
#[derive(Debug, Clone)]
pub struct Call {
    /// The subcommand.
    pub cmd: String,
    /// The request on stdin.
    pub request: Value,
    /// The request as ephor wrote it, byte for byte.
    pub raw: String,
    /// The answer on stdout, if any was printed whole.
    pub answer: Option<Value>,
    /// What it wrote to stderr.
    pub err: String,
    /// Whether the answer was kept from ephor, an acknowledgement lost.
    pub lost: bool,
}

/// Every call so far, oldest first.
pub fn calls(log: &Path) -> Vec<Call> {
    let mut stems: Vec<String> = entries(log, ".cmd");
    stems.sort();
    stems
        .into_iter()
        .map(|stem| {
            let read = |ext: &str| fs::read_to_string(log.join(format!("{stem}{ext}")));
            let out = read(".out").unwrap_or_default();
            let raw = read(".in").unwrap_or_default();
            Call {
                cmd: read(".cmd").unwrap_or_default(),
                request: serde_json::from_str(&raw).unwrap_or(Value::Null),
                raw,
                answer: (!out.trim().is_empty()).then(|| {
                    serde_json::from_str(&out)
                        .unwrap_or_else(|e| panic!("akoe-forge printed {out:?}, not JSON: {e}"))
                }),
                err: read(".err").unwrap_or_default(),
                lost: log.join(format!("{stem}.lost")).exists(),
            }
        })
        .collect()
}

/// Every `reply` call, oldest first.
pub fn reply_calls(log: &Path) -> Vec<Call> {
    calls(log)
        .into_iter()
        .filter(|c| c.cmd == "reply")
        .collect()
}

/// Every envelope `akoe attention` wrote, oldest first.
pub fn envelopes(log: &Path) -> Vec<Value> {
    let mut stems = entries(log, ".answer");
    stems.sort();
    stems
        .iter()
        .map(|s| {
            let text = fs::read_to_string(log.join(format!("{s}.answer"))).unwrap();
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{text:?} is not JSON: {e}"))
        })
        .collect()
}

/// Holds every logged request, answer and envelope to the vendored schemas;
/// answers how many answers and envelopes were held.
pub fn check_log(log: &Path) -> usize {
    let schemas = EphorSchemas::load();
    let mut held = 0;
    for call in calls(log) {
        schemas
            .check_forge("request", &call.request)
            .unwrap_or_else(|e| panic!("ephor's {} request: {e}", call.cmd));
        let def = match call.cmd.as_str() {
            "capabilities" => "capabilities_response",
            "messages" => "messages_response",
            "reply" => "reply_response",
            "settle" => "settle_response",
            other => panic!("ephor ran akoe-forge {other:?}, which it does not take"),
        };
        if let Some(answer) = &call.answer {
            schemas
                .check_forge(def, answer)
                .unwrap_or_else(|e| panic!("akoe-forge {}: {e}", call.cmd));
            held += 1;
        }
    }
    for envelope in envelopes(log) {
        schemas
            .check_answer(&envelope)
            .unwrap_or_else(|e| panic!("akoe attention: {e}"));
        held += 1;
    }
    held
}

fn entries(log: &Path, ext: &str) -> Vec<String> {
    fs::read_dir(log)
        .map(|dir| {
            dir.filter_map(|e| {
                let name = e.ok()?.file_name().into_string().ok()?;
                name.strip_suffix(ext).map(str::to_owned)
            })
            .collect()
        })
        .unwrap_or_default()
}
