//! What mail cannot report is stated: `akoe config show` gives each mail
//! account mail's line of the table in words, edits none and deletions not
//! reported, whether or not the account is paired yet, since the line is the
//! network's (§FS-record.6.3).

use super::world::{NO_SOURCE, World};

/// `akoe config show`'s `cannot_report` for `mail-me`.
fn cannot_report(w: &World) -> Vec<String> {
    let shown = w.akoe_json(&["config", "show"]);
    let account = &shown["accounts"][0];
    assert_eq!(account["account"], "mail-me", "{shown:#}");
    account["cannot_report"]
        .as_array()
        .unwrap_or_else(|| panic!("no cannot_report in {shown:#}"))
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect()
}

/// Mail's line of the table, as `akoe config show` words it.
fn mail_line(cannot: &[String]) {
    assert!(
        cannot
            .iter()
            .any(|c| c == "edits: none: a sent message is never edited"),
        "{cannot:?}"
    );
    assert!(
        cannot.iter().any(|c| c
            == "deletions: not reported: a message deleted from the server is no longer read, \
                and leaves the answer unmarked"),
        "{cannot:?}"
    );
}

#[test]
fn config_show_states_mail_s_line_before_and_after_pairing() {
    // §FS-record.6.3: "akoe config show states each account's line of this table in words".
    // Declared with no scope, mail-me has no source yet (§FS-record.7.3);
    // unpaired.rs holds the read of a scope with no secret.
    let w = World::declared();
    assert_eq!(w.messages(), Err((1, NO_SOURCE.to_owned())));
    mail_line(&cannot_report(&w));
    let w = World::started();
    mail_line(&cannot_report(&w));
}
