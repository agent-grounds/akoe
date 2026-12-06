//! A source that cannot vouch, against the pinned ephor (§FS-loop.2.1): the
//! mail server refuses the login, the source fails whole with one line naming
//! the account and the cause, and ephor keeps its last rows, marked stale, so
//! the failure never reads as "nothing new".

use akoe_testkit::imap::{Action, Fault};
use serde_json::json;

use crate::loop_pin;
use crate::loop_world::{World, said};

const ROW: &str = "mail-me:k1";

#[test]
fn a_refused_login_fails_the_source_and_keeps_its_rows() {
    let Some(ephor) = loop_pin::ephor("loop_vouch") else {
        return;
    };
    let mut w = World::new(ephor);
    let o12 = "<o12@supplier.example.org>";
    w.deliver(
        o12,
        "Order 12",
        "Can you confirm?",
        None,
        "2026-12-01T09:00:00Z",
    );
    w.refreshed();
    let before = w.listed(ROW);

    let refused = Action::No("[AUTHENTICATIONFAILED] Invalid credentials".into());
    w.peers.imap.fault(Fault::new("LOGIN", refused));
    let out = w.refresh();
    assert!(!out.status.success(), "{}", said(&out));
    // §FS-record.1.2.1's line for a read that could not finish.
    let line = "mail-me: cannot vouch: login to the IMAP server did not finish";
    assert!(said(&out).contains(line), "{}", said(&out));
    let row = w.listed(ROW);
    assert_eq!(
        row["raw"]["threads"], before["raw"]["threads"],
        "the rows stay"
    );
    let status = w.json(&["status"]);
    let slots = status.as_array().expect("status lists projects");
    let supplier = slots.iter().find(|p| p["project"] == "supplier").unwrap();
    let slot = &supplier["providers"]["mail-me"];
    assert_eq!(
        (&slot["ok"], &slot["stale"]),
        (&json!(false), &json!(true)),
        "{slot}"
    );
    assert_eq!(slot["matters"][0]["key"], ROW, "{slot}");
    assert!(slot["error"].as_str().unwrap().contains(line), "{slot}");

    // The next login is taken, and the source vouches again.
    w.refreshed();
    assert_eq!(w.listed(ROW)["raw"]["threads"], before["raw"]["threads"]);
}
