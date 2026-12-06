//! Akoe's own keys against the pinned ephor (§FS-record.6.2, §FS-loop.7): an
//! edited chat message is reported with its newest words at its original time,
//! carrying `"revision": 2`, `"edited": true` and `"deleted": false`, and
//! ephor shows it exactly as it shows the same answer without those keys
//! (§FS-loop.7.3). ephor's schemas admit keys they do not name, so only the
//! loop shows that they change nothing.
//!
//! The comparison is made on one row: refreshed once from `akoe-forge`, then
//! once from the same answer with the three keys taken out, served by a block
//! that differs only in its `command`.

use serde_json::{Value, json};

use crate::loop_contract;
use crate::loop_pin;
use crate::loop_script as fake;
use crate::loop_world::{ANA, World, write_json};

/// The three keys ephor does not read yet.
const OWN_KEYS: [&str; 3] = ["revision", "edited", "deleted"];

#[test]
fn akoes_own_keys_change_nothing_in_the_feed() {
    let Some(ephor) = loop_pin::ephor("loop_keys") else {
        return;
    };
    let mut w = World::new(ephor);
    let row = format!("wa-me-direct:{ANA}~1");
    fake::from_ana(&w.wa, "m1", "2026-12-04T18:02:11Z", "€100");
    let edit = json!({"kind": "edited", "message": "m1", "words": "€1,000",
                      "at": "2026-12-04T18:05:00Z"});
    fake::send(&w.wa, fake::step(edit));
    w.content("€1,000");
    w.content("€100");
    w.refresh_until("the edit", |w| {
        w.row(&row)
            .is_some_and(|r| r["raw"]["threads"][0]["messages"][0]["text"] == "€1,000")
    });
    let shown = w.listed(&row);

    // Akoe sent its keys: the newest words, the original time, no marker.
    let answer = last_answer(&w, "wa-me-direct");
    let sent = &answer[0]["threads"][0]["messages"][0];
    assert_eq!(
        (&sent["revision"], &sent["edited"], &sent["deleted"]),
        (&json!(2), &json!(true), &json!(false)),
        "{sent}"
    );
    assert_eq!(sent["text"], "€1,000");
    let message = &shown["raw"]["threads"][0]["messages"][0];
    assert_eq!(message["text"], "€1,000", "no [edited] marker: {message}");
    assert_eq!(message["when"], "2026-12-04T18:02:11+00:00", "{message}");

    // The same answer without them, through a block that differs in `command`.
    let stripped = strip(answer);
    let file = w.dir().join("stripped.json");
    write_json(&file, &stripped);
    let script = w.dir().join("bin").join("akoe-forge-stripped");
    let wrapper = w.dir().join("bin").join("akoe-forge");
    std::fs::write(
        &script,
        format!(
            "#!/usr/bin/env bash\ncase \"$1\" in\n  messages) cat >/dev/null; cat '{}' ;;\n  \
             *) exec '{}' \"$@\" ;;\nesac\n",
            file.display(),
            wrapper.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let pasted = w.status();
    let mut status = pasted.clone();
    for block in status["sources"].as_array_mut().unwrap() {
        if block["provider"] == "wa-me-direct" {
            block["command"] = json!(script);
        }
    }
    w.configure(status);
    w.refreshed();
    assert_eq!(w.listed(&row), shown, "ephor shows the message as it did");
    w.configure(pasted);
    w.refreshed();
    assert_eq!(w.listed(&row), shown);
}

/// The newest `messages` answer for `provider`.
fn last_answer(w: &World, provider: &str) -> Value {
    loop_contract::calls(&w.forge_log())
        .into_iter()
        .filter(|c| c.cmd == "messages" && c.request["config"]["provider"] == provider)
        .filter_map(|c| c.answer)
        .next_back()
        .expect("a messages answer")
}

/// `answer` with Akoe's own keys taken off every message.
fn strip(mut answer: Value) -> Value {
    for unit in answer.as_array_mut().unwrap() {
        for thread in unit["threads"].as_array_mut().unwrap() {
            for message in thread["messages"].as_array_mut().unwrap() {
                let m = message.as_object_mut().unwrap();
                for key in OWN_KEYS {
                    m.remove(key);
                }
            }
        }
    }
    answer
}
