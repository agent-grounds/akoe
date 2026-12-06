//! Settle against the pinned ephor (§FS-interfaces.3.3, §FS-loop.5): `s` on a
//! mail row moves the thread to the archive folder, `akoe-forge` answers `{}`,
//! ephor writes the done mark `m` writes, and Akoe keeps reporting the
//! thread, so the supplier's next mail brings the row back. `s` on a chat row
//! is refused with a diagnosis, and so is one on a server without `MOVE`;
//! neither changes anything.

use serde_json::json;

use crate::loop_contract;
use crate::loop_pin;
use crate::loop_script as fake;
use crate::loop_world::{ANA, Options, World, read_json, said};

const ROW: &str = "mail-me:k1";
const O12: &str = "<o12@supplier.example.org>";

/// How many matters ephor's overview counts unread.
pub(crate) fn unread(w: &World) -> u64 {
    w.json(&["waiting"])["overview"]["unread"]
        .as_u64()
        .expect("the overview counts unread matters")
}

fn folder(w: &World, name: &str) -> usize {
    w.peers.imap.folder(name).map_or(0, |f| f.messages.len())
}

#[test]
fn settle_on_a_mail_row_marks_it_done_and_the_next_mail_brings_it_back() {
    let Some(ephor) = loop_pin::ephor("loop_settle mail") else {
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
    assert_eq!(unread(&w), 1);
    let out = w.json(&["settle", ROW]);
    assert_eq!(out, json!({"ok": true, "says": "✓ settled at mail-me"}));
    let settled = loop_contract::calls(&w.forge_log())
        .into_iter()
        .find(|c| c.cmd == "settle")
        .expect("ephor ran akoe-forge settle");
    assert_eq!(settled.request["target"], "k1");
    assert_eq!(settled.answer, Some(json!({})));
    assert_eq!((folder(&w, "INBOX"), folder(&w, "Archive")), (0, 1));
    assert_eq!(w.peers.imap.log().count("UID MOVE"), 1);
    // The done mark is the one `m` writes: the row is read, and still listed.
    let seen = read_json(&w.dir().join("state/ephor/seen.json"));
    assert!(seen.to_string().contains(ROW), "{seen}");
    assert_eq!(unread(&w), 0);
    w.refreshed();
    assert_eq!(unread(&w), 0, "Akoe keeps reporting it, unmoved");
    let row = w.listed(ROW);
    assert_eq!(
        row["raw"]["threads"][0]["messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // The supplier's next mail brings it back.
    w.deliver(
        "<o13@supplier.example.org>",
        "Re: Order 12",
        "Shall I ship today?",
        Some(O12),
        "2026-12-02T09:00:00Z",
    );
    w.refreshed();
    let row = w.listed(ROW);
    assert_eq!(
        row["raw"]["threads"][0]["messages"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(row["needs_response"], true, "{row}");
    assert_eq!(unread(&w), 1);
}

#[test]
fn settle_on_a_chat_row_is_refused_and_changes_nothing() {
    let Some(ephor) = loop_pin::ephor("loop_settle chat") else {
        return;
    };
    let mut w = World::new(ephor);
    let row = format!("wa-me-direct:{ANA}~1");
    fake::from_ana(&w.wa, "m1", "2026-12-01T08:00:00Z", "Lunch at 1?");
    w.content("Lunch at 1?");
    w.refresh_until("Ana's message", |w| w.row(&row).is_some());
    let before = w.listed(&row);
    let out = w.ephor(&["settle", &row, "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let refused: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(refused["ok"], false, "{refused}");
    let diagnosis = "wa-me: refused: settle: a chat is never archived";
    assert!(
        refused["says"].as_str().unwrap().contains(diagnosis),
        "{refused}"
    );
    let call = loop_contract::calls(&w.forge_log())
        .into_iter()
        .find(|c| c.cmd == "settle")
        .expect("ephor ran akoe-forge settle");
    assert_eq!((call.answer, call.err.trim()), (None, diagnosis));
    assert_eq!(unread(&w), 1, "no done mark");
    assert!(
        !w.wa
            .records()
            .unwrap()
            .iter()
            .any(|r| format!("{r:?}").contains("Settle"))
    );
    w.refreshed();
    assert_eq!(w.listed(&row), before, "the next answer is unchanged");
}

#[test]
fn settle_on_a_server_without_move_is_refused_and_moves_nothing() {
    let Some(ephor) = loop_pin::ephor("loop_settle no move") else {
        return;
    };
    let mut options = Options::default();
    options.imap.offers_move = false;
    let mut w = World::with(ephor, options);
    w.deliver(
        O12,
        "Order 12",
        "Can you confirm?",
        None,
        "2026-12-01T09:00:00Z",
    );
    w.refreshed();
    let out = w.ephor(&["settle", ROW, "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let refused: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let diagnosis = "mail-me: refused: settle: this IMAP server does not offer MOVE";
    assert!(
        refused["says"].as_str().unwrap().contains(diagnosis),
        "{refused}"
    );
    assert_eq!((folder(&w, "INBOX"), folder(&w, "Archive")), (1, 0));
    assert_eq!(w.peers.imap.log().count("UID COPY"), 0);
    assert_eq!(unread(&w), 1, "no done mark");
}
