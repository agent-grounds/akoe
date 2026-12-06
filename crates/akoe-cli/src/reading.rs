//! The commands that read and need no password: `akoe status`, `akoe config
//! show`, `akoe config sources` and `akoe attention` (§FS-interfaces.7).
//!
//! Each asks `read.sock` and prints `akoed`'s answer for a person, except
//! `akoe attention`, which writes ephor's custom-status envelope to the file
//! `$EPHOR_ANSWER` names and exits 0, or 69 when `akoed` cannot be reached,
//! never 75, which ephor reads as parked (§AR-forge.7). The output of
//! `config sources` goes to the caller only and is never logged
//! (§AR-forge.5).

use std::fs;

use akoe_rpc::exit;
use akoe_rpc::request::{AttentionRequest, ConfigShowRequest, ConfigSourcesRequest, StatusRequest};

use crate::Run;
use crate::attention::envelope;
use crate::report::{Style, Who, print_json};

/// `akoe status`: whether each account vouches, and why not.
pub fn status(run: &mut Run<'_, '_>) -> u8 {
    run.render(&Who::Akoe, StatusRequest {}, Style::Pretty, |_| exit::OK)
}

/// `akoe config show`: each account's configuration as Akoe applies it.
pub fn config_show(run: &mut Run<'_, '_>) -> u8 {
    run.render(&Who::Akoe, ConfigShowRequest {}, Style::Pretty, |_| {
        exit::OK
    })
}

/// `akoe config sources`: what Akoe proposes for ephor's configuration, as
/// one JSON object the person pastes from.
pub fn config_sources(run: &mut Run<'_, '_>) -> u8 {
    run.render(&Who::Akoe, ConfigSourcesRequest {}, Style::Pretty, |_| {
        exit::OK
    })
}

/// `akoe attention`: the envelope to `$EPHOR_ANSWER`, or to stdout where no
/// summons named a file, as when a person runs it at a terminal.
pub fn attention(run: &mut Run<'_, '_>) -> u8 {
    let answer = match run.client.call(AttentionRequest {}) {
        Ok(answer) => answer,
        Err(e) => return run.fail(&Who::Akoe, &e),
    };
    let envelope = envelope(answer);
    let Some(path) = run.io.answer_file.clone() else {
        return run.print(&envelope, Style::Line, exit::OK);
    };
    let mut text = Vec::new();
    let written =
        print_json(&mut text, &envelope, Style::Line).and_then(|()| fs::write(&path, text));
    match written {
        Ok(()) => exit::OK,
        Err(e) => {
            let line = format!("akoe: cannot write the answer to {}: {e}", path.display());
            run.say(&line);
            exit::INTERNAL
        }
    }
}
