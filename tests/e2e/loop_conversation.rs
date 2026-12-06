//! §FS-loop from the first refresh to retirement, against the pinned ephor:
//! the pasted sources (§FS-loop.1.3), the supplier's mail reaching the feed
//! (§FS-loop.2), the owner's drafted answer posted through `akoe-forge
//! reply` (§FS-loop.3.1, §FS-loop.3.2), read back as the owner's
//! (§FS-loop.3.3), and the row staying until a person retires it in Akoe,
//! which ephor's own `work retire` refuses by its `forge` guard
//! (§FS-loop.3.4).

use serde_json::json;

use crate::loop_contract;
use crate::loop_pin;
use crate::loop_world::{SUPPLIER, World, said};

const ROW: &str = "mail-me:k1";
const O12: &str = "<o12@supplier.example.org>";

#[test]
fn a_mail_goes_round_the_loop_and_stays_until_a_person_retires_it() {
    let Some(ephor) = loop_pin::ephor("loop_conversation") else {
        return;
    };
    let mut w = World::new(ephor);
    // §FS-loop.1.3: the blocks are pasted unchanged, the rest as proposed.
    let block = &w.proposal["sources"][0];
    assert_eq!(
        (&block["provider"], &block["account"], &block["scope"]),
        (&json!("mail-me"), &json!("mail-me"), &json!("all"))
    );
    assert_eq!(block["timeout_seconds"], 60);
    assert_eq!(w.status()["sources"], w.proposal["sources"]);
    assert_eq!(
        w.proposal["providers"]["me"],
        json!([{"provider": "custom-status", "command": "akoe attention", "format": "answer"}])
    );
    let listed = |key: &str| w.proposal[key].to_string().contains("\"mail-me\"");
    assert!(listed("private_sources") && listed("fallback_sources"));

    // §FS-loop.2: the next refresh reads the mail and ephor shows it waiting.
    w.deliver(
        O12,
        "Order 12",
        "Can you confirm order 12?",
        None,
        "2026-12-01T09:00:00Z",
    );
    w.refreshed();
    let row = w.listed(ROW);
    assert_eq!(
        (&row["project"], &row["title"]),
        (&json!("supplier"), &json!("Order 12"))
    );
    assert_eq!(row["needs_response"], true, "{row}");
    let thread = row["raw"]["threads"][0].clone();
    assert_eq!(thread["awaits_reader"], true, "{row}");
    assert_eq!(thread["reply"]["generation"], 1, "{row}");
    let order: Vec<String> = loop_contract::calls(&w.forge_log())
        .into_iter()
        .map(|c| c.cmd)
        .collect();
    assert_eq!(
        order.first().map(String::as_str),
        Some("capabilities"),
        "{order:?}"
    );
    assert!(order.contains(&"messages".to_owned()), "{order:?}");

    // §FS-loop.3.1: the draft is ephor's, written under the private root.
    let draft = w.draft(ROW, "Thanks, confirmed.");
    assert!(
        draft.starts_with(w.dir().join("private")),
        "{}",
        draft.display()
    );
    let shown = w.thread(ROW);
    assert_eq!(shown["draft"]["text"], "Thanks, confirmed.", "{shown}");
    assert_eq!(shown["draft"]["target"]["generation"], 1, "{shown}");

    // §FS-loop.3.2: `p` posts it; Akoe attempts it once, as Reply All.
    let out = w.reply(ROW, None);
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("reply posted"), "{}", said(&out));
    let sent = w.peers.smtp.submissions();
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].rcpt_to.iter().any(|r| r.contains(SUPPLIER)),
        "{sent:?}"
    );
    let data = String::from_utf8_lossy(&sent[0].data);
    assert!(data.contains(&format!("In-Reply-To: {O12}")), "{data}");
    let call = loop_contract::calls(&w.forge_log())
        .into_iter()
        .find(|c| c.cmd == "reply")
        .expect("ephor ran akoe-forge reply");
    assert_eq!(call.answer, Some(json!({"status": "accepted"})));
    assert_eq!(call.request["target"], thread["reply"]);
    assert_eq!(call.request["text"], "Thanks, confirmed.");

    // §FS-loop.3.3: the sent copy comes back as the owner's; the row stops waiting.
    w.eventually("the Sent copy", || {
        w.peers
            .imap
            .folder("Sent")
            .is_some_and(|f| !f.messages.is_empty())
    });
    w.refreshed();
    let row = w.listed(ROW);
    let thread = &row["raw"]["threads"][0];
    let last = thread["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(
        (&last["mine"], &last["text"]),
        (&json!(true), &json!("Thanks, confirmed."))
    );
    assert_eq!(row["needs_response"], false, "{row}");
    assert!(thread.get("awaits_reader").is_none(), "{row}");
    assert_eq!(thread["reply"]["generation"], 2, "{row}");

    // §FS-loop.3.4: no age or quiet removes it; a refresh with nothing new keeps it.
    w.refreshed();
    let quiet = w.listed(ROW);
    assert_eq!(quiet["raw"], row["raw"], "nothing moved");
    assert_eq!(quiet["updated_at"], row["updated_at"]);
    let board = w
        .on_board(ROW)
        .expect("the answer plan is on the work board");
    let tickets = board["tickets"].as_array().unwrap();
    assert!(tickets.iter().all(|t| t["running"] == false), "{board}");

    // A person retires it in Akoe; ephor's views lose the row, the plan stays.
    assert_eq!(
        w.akoe(&["retire", ROW]),
        (0, json!({"account": "mail-me", "unit": "k1"}))
    );
    w.refreshed();
    assert!(w.row(ROW).is_none(), "{:?}", w.feed());
    assert!(
        w.on_board(ROW).is_some(),
        "the plan stays on the work board"
    );
    assert!(
        !w.waiting_names(ROW),
        "neither gated nor running, so not on Waiting"
    );
    let out = w.ephor(&["work", "retire", "--item", ROW, "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let refused: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(refused["refused"]["guard"], "forge", "{refused}");
    assert_eq!(refused["retired"], false, "{refused}");
    assert!(w.on_board(ROW).is_some(), "a refusal moves nothing");
    let runner = std::fs::read_to_string(w.dir().join("rhei.calls")).unwrap_or_default();
    let runs = runner
        .lines()
        .filter(|l| l.starts_with("run ") && *l != "run --help");
    assert_eq!(runs.count(), 0, "the bound runner ran nothing: {runner}");
    assert_eq!(w.submissions(), 1, "nothing was sent twice");
    assert!(w.check() > 0);
}
