//! §FS-record.6.1's example against the pinned ephor, on `mail-me`: a reply
//! the owner sends from the phone is filed in the Sent folder, the next
//! refresh reports it with `mine: true`, and ephor stops showing the row as
//! waiting. Nothing goes through Akoe's send path: no operation, no SMTP
//! submission.

use serde_json::json;

use crate::loop_contract::reply_calls;
use crate::loop_pin;
use crate::loop_world::{OWNER, World};

const ROW: &str = "mail-me:k1";
const O12: &str = "<o12@supplier.example.org>";

#[test]
fn a_reply_sent_from_the_phone_stops_the_row_waiting_after_the_next_refresh() {
    let Some(ephor) = loop_pin::ephor("loop_own") else {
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
    let row = w.listed(ROW);
    assert_eq!(row["needs_response"], true, "{row}");
    assert_eq!(row["raw"]["threads"][0]["awaits_reader"], true, "{row}");
    assert_eq!(row["raw"]["threads"][0]["reply"]["generation"], 1);

    // The owner answers from the phone, which files the reply in Sent.
    w.file_sent(
        "<p1@example.org>",
        "Re: Order 12",
        "Confirmed, ten crates.",
        O12,
        "2026-12-01T10:00:00Z",
    );
    assert_eq!(
        w.listed(ROW)["needs_response"],
        true,
        "ephor shows what it last fetched"
    );

    // The next refresh reports it as the owner's; the row no longer waits.
    w.refreshed();
    let row = w.listed(ROW);
    let thread = &row["raw"]["threads"][0];
    let messages = thread["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2, "{row}");
    let last = &messages[1];
    assert_eq!(
        (&last["author"], &last["mine"], &last["text"]),
        (
            &json!(OWNER),
            &json!(true),
            &json!("Confirmed, ten crates.\r\n")
        ),
        "{row}"
    );
    assert_eq!(row["needs_response"], false, "{row}");
    assert!(thread.get("awaits_reader").is_none(), "{row}");
    assert_eq!(
        thread["reply"]["generation"], 2,
        "observed, it moves the thread"
    );

    // Nothing was sent through Akoe.
    assert!(reply_calls(&w.forge_log()).is_empty());
    assert_eq!(w.smtp_attempts(), 0);
    assert_eq!(w.akoe(&["operation", "--account", "mail-me", "1"]).0, 5);
}
