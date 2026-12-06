//! A mail account split by label on the fake network: a read marks a thread
//! selected only for the scope that holds it, so another scope's read never
//! moves the mark that keeps it selected (§AR-networks.4, §AR-networks.4.1,
//! §AR-store.2).

use akoe_rpc::request::MessagesRequest;
use akoe_store::Store;
use akoe_testkit::Akoed;

use crate::read_mail::crates_thread;
use crate::script::send;

const MAIN: &str = r#"accounts = ["mail-me"]

[identities]
mail = ["owner@example.org"]
"#;

/// `mail-me` split by label: `all` holds the threads in no label room,
/// `sourcing` the room `suppliers`.
const SPLIT: &str = r#"network = "mail"

[mail]
address = "owner@example.org"
imap = { host = "imap.example.org" }
smtp = { host = "smtp.example.org" }

[[scope]]
provider = "mail-me"
name = "all"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive"
selection = "all-delivered"
labels = "none"

[[scope]]
provider = "mail-me-sourcing"
name = "sourcing"
folders = ["INBOX"]
sent = "Sent"
archive = "Archive/Sourcing"
selection = "all-delivered"
labels = ["suppliers"]
"#;

#[test]
fn a_read_marks_a_thread_selected_only_for_the_scope_that_holds_it() {
    // §AR-networks.4 step 4: another scope's read never moves the mark that keeps it selected.
    let mut d = Akoed::new().expect("the test binaries are built");
    d.write_config(MAIN, &[("mail-me", SPLIT)]).unwrap();
    send(&d.fake("mail-me").unwrap(), crates_thread());
    d.start().unwrap();
    let read = |scope: &str| {
        let request = MessagesRequest {
            account: "mail-me".parse().unwrap(),
            scope: scope.parse().unwrap(),
        };
        d.client().call(request).unwrap().units.len()
    };
    let mark = || {
        let mut store = Store::open(&d.store_path("mail-me")).unwrap();
        let tx = store.read().unwrap();
        tx.conversations()
            .unwrap()
            .remove(0)
            .selected
            .map(|(_, v)| v)
    };
    assert_eq!(read("sourcing"), 0, "a thread in no label room is all's");
    assert_eq!(mark(), None, "sourcing marked a thread it does not hold");
    assert_eq!(read("all"), 1);
    let by_all = mark();
    assert!(by_all.is_some());
    assert_eq!(read("sourcing"), 0);
    assert_eq!(mark(), by_all, "sourcing moved all's mark");
    assert_eq!(read("all"), 1);
}
