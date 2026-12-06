//! §FS-loop.4 against the pinned ephor: a reply whose acknowledgement was
//! lost after the final `.` is `unknown` in Akoe and held in ephor, and
//! `akoe:attention` asks for the owner under `me` (§FS-interfaces.8) until
//! the operation is resolved in Akoe, whatever ephor's saved send says. After
//! a resolution in ephor alone, ephor refuses a repeat itself and the next
//! draft reaches Akoe only once the thread has moved (§FS-loop.4.1).

use serde_json::{Value, json};

use akoe_testkit::smtp::{Reaction, SmtpFault, Step};

use crate::loop_contract;
use crate::loop_pin;
use crate::loop_world::{World, said};

const ROW: &str = "mail-me:k1";
const O12: &str = "<o12@supplier.example.org>";
const ATTENTION: &str = "akoe:attention";

fn reply_calls(w: &World) -> Vec<loop_contract::Call> {
    loop_contract::reply_calls(&w.forge_log())
}

/// The `akoe:attention` row, asserting it is the answer's only matter, keyed
/// as ephor keys a custom-status answer, under `me`.
fn attention(w: &World) -> Value {
    let row = w.listed(ATTENTION);
    assert_eq!(
        (&row["project"], &row["kind"]),
        (&json!("me"), &json!("status"))
    );
    assert_eq!(row["raw"]["state"], "attention", "{row}");
    assert!(row["raw"].get("terminal").is_none(), "{row}");
    row
}

#[test]
fn an_unknown_resolved_in_ephor_alone_still_blocks_the_thread_and_asks() {
    let Some(ephor) = loop_pin::ephor("loop_unknown") else {
        return;
    };
    let mut w = World::new(ephor);
    w.deliver(
        O12,
        "Order 12",
        "Can you confirm order 12?",
        None,
        "2026-12-01T09:00:00Z",
    );
    w.refreshed();
    assert!(w.row(ATTENTION).is_none(), "nothing asks yet");

    // `p` on "See you Monday": the connection drops after the final `.`.
    w.peers
        .smtp
        .fault(SmtpFault::new(Step::Message, Reaction::Drop));
    w.draft(ROW, "See you Monday");
    let out = w.reply(ROW, None);
    let note = "mail-me: operation 1 may have reached the network; resolve it with akoe resolve";
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(said(&out).contains(note), "{}", said(&out));
    assert_eq!(
        reply_calls(&w)[0].answer,
        Some(json!({"status": "unknown", "note": note}))
    );
    assert_eq!(w.submissions(), 1, "the message reached the server whole");
    assert!(
        w.thread(ROW).get("pending_reply").is_some(),
        "ephor holds its send"
    );

    // The next refresh asks for the owner under `me`, naming operation 1.
    w.refreshed();
    let row = attention(&w);
    assert_eq!(row["needs_response"], true, "{row}");
    assert_eq!(
        row["title"],
        "Akoe: 1 needs you: mail-me operation 1 may have reached the network"
    );
    let item = &row["raw"]["items"][0];
    assert_eq!(
        (
            &item["item"],
            &item["account"],
            &item["operation"],
            &item["row"]
        ),
        (
            &json!("operation"),
            &json!("mail-me"),
            &json!(1),
            &json!(ROW)
        )
    );
    assert_eq!(
        item["resolve"],
        "sudo -u akoe akoe resolve mail-me 1 sent|not-sent"
    );

    // Resolved in ephor alone: Akoe cannot see it, and the row still asks.
    w.ok(&["reply", ROW, "--resolve", "sent"]);
    w.refreshed();
    assert_eq!(attention(&w)["needs_response"], true);
    // §FS-loop.4.1: ephor itself refuses a repeat on the descriptor it confirmed.
    let calls = reply_calls(&w).len();
    let out = w.reply(ROW, Some("Also Tuesday?"));
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let repeat =
        "The confirmed reply descriptor is unchanged; refresh before an intentional repeat";
    assert!(said(&out).contains(repeat), "{}", said(&out));
    assert_eq!(reply_calls(&w).len(), calls, "Akoe was not asked");

    // The supplier writes again; the next draft reaches Akoe, which refuses it.
    w.deliver(
        "<o13@supplier.example.org>",
        "Re: Order 12",
        "Did you get it?",
        Some(O12),
        "2026-12-01T10:00:00Z",
    );
    w.refreshed();
    w.draft(ROW, "Yes, sent Monday.");
    let out = w.reply(ROW, None);
    let blocked = "mail-me: blocked: operation 1 may have been accepted; nothing sent";
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains(&format!("Reply not sent: {blocked}")),
        "{}",
        said(&out)
    );
    let last = reply_calls(&w).pop().unwrap();
    assert_eq!(
        last.answer,
        Some(json!({"status": "refused", "note": blocked}))
    );
    assert_eq!(
        w.thread(ROW)["draft"]["text"],
        "Yes, sent Monday.",
        "the draft is kept"
    );
    w.refreshed();
    let row = attention(&w);
    assert_eq!(row["needs_response"], true, "{row}");
    assert_eq!(row["raw"]["items"][0]["operation"], 1, "{row}");
    assert_eq!(w.submissions(), 1);

    // Resolved in Akoe, nothing is listed, and the next draft posts.
    assert_eq!(w.akoe(&["resolve", "mail-me", "1", "sent"]).0, 0);
    w.refreshed();
    assert!(w.row(ATTENTION).is_none(), "{:?}", w.feed());
    w.draft(ROW, "Yes, sent Monday.");
    let out = w.reply(ROW, None);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(
        reply_calls(&w).pop().unwrap().answer,
        Some(json!({"status": "accepted"}))
    );
    assert_eq!(w.submissions(), 2);
}
