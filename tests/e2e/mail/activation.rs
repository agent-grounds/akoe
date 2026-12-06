//! Activating the synthetic mail account: `akoe pair` offers the filtered
//! scope first, its start date 30 days back as a real date, beside all
//! delivered mail from the beginning, each saying what it leaves out; nothing
//! is written or filtered until the person confirms; `akoe config show` then
//! says what the account reads, and `akoe config sources` gives ephor its
//! block (§FS-loop.1.2, §FS-loop.1.3, §FS-record.7.2, §FS-record.7.3).

use std::time::{SystemTime, UNIX_EPOCH};

use akoe_model::Timestamp;
use serde_json::{Value, json};

use super::world::{NO_SOURCE, OWNER, World, ids, to_owner};

/// The date 30 days before today, as the activation fills it in.
fn thirty_days_back() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let today = Timestamp::from_unix_nanos(nanos as i128).unwrap().date();
    today.days_before(30).unwrap().to_string()
}

/// `akoe pair mail-me`, typing `typed`: exit, the answer and what it asked.
fn pair(w: &World, typed: &str) -> (i32, Value, String) {
    let (code, out, err) = w.akoe_typed(&["pair", "mail-me"], Some(typed));
    let answer = serde_json::from_str(&out).unwrap_or(Value::Null);
    (code, answer, err)
}

/// The provider, the password, the folders, Sent and the archive as
/// preselected, then the scope `choice` and the confirmation `yes`.
fn typed(first: bool, choice: &str, yes: &str) -> String {
    let provider = if first { "mail-me\n" } else { "" };
    format!("{provider}app-password\n\n\n\n{choice}\n{yes}\n")
}

#[test]
fn the_owner_pairs_mail_me_and_confirms_all_delivered_mail() {
    // §FS-loop.1.2: the filtered scope is offered first; the owner confirms all delivered mail.
    let w = World::declared();
    // §FS-record.7.3: declared with no scope, it has no source to read.
    assert_eq!(w.messages(), Err((1, NO_SOURCE.to_owned())));
    let sources = w.akoe_json(&["config", "sources"]);
    assert_eq!(sources["sources"], json!([]), "no block before pairing");
    let (code, answer, asked) = pair(&w, &typed(true, "2", "y"));
    assert_eq!(code, 0, "{asked}");
    let since = thirty_days_back();
    let filtered = format!(
        "from {since}: mail from people you have written to, plus mail to you that is not list \
         or bulk mail"
    );
    let all = "all delivered mail, from the beginning";
    let (f, a) = (asked.find(&filtered), asked.find(all));
    assert!(
        f.is_some() && a.is_some() && f < a,
        "filtered first:\n{asked}"
    );
    assert!(
        asked.contains("leaves out a first Bcc-only invoice"),
        "{asked}"
    );
    assert!(
        asked.contains("nothing delivered to the folders it reads"),
        "{asked}"
    );
    assert_eq!(answer["identity"], OWNER);
    // `akoe config show` says what mail-me reads, and what mail cannot report.
    let shown = w.akoe_json(&["config", "show"]);
    let account = &shown["accounts"][0];
    assert_eq!(account["account"], "mail-me");
    let scope = &account["scopes"][0];
    assert_eq!(scope["network"]["selection"], "all-delivered", "{scope:#}");
    assert_eq!(scope["network"]["archive"], "Archive");
    assert_eq!(scope["network"]["sent"], "Sent");
    assert_eq!(scope["owner"], json!([OWNER]));
    assert!(
        scope.get("start_date").is_none_or(Value::is_null),
        "{scope:#}"
    );
    let cannot: Vec<&str> = account["cannot_report"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    assert!(
        cannot.iter().any(|c| c.starts_with("edits: none")),
        "{cannot:?}"
    );
    assert!(
        cannot
            .iter()
            .any(|c| c.starts_with("deletions: not reported")),
        "{cannot:?}"
    );
    // §FS-loop.1.3: the block ephor's status.json takes, unchanged.
    let sources = w.akoe_json(&["config", "sources"]);
    assert_eq!(
        sources["sources"],
        json!([{"provider": "mail-me", "command": "/usr/bin/akoe-forge", "account": "mail-me",
                "scope": "all", "timeout_seconds": 60}])
    );
    assert_eq!(sources["private_sources"], json!(["mail-me"]));
    assert_eq!(sources["fallback_sources"], json!({"me": ["mail-me"]}));
    assert_eq!(
        sources["providers"],
        json!({"me": [{"provider": "custom-status", "command": "akoe attention",
                       "format": "answer"}]})
    );
    assert!(w.refresh().is_empty(), "a quiet mailbox is an empty answer");
}

#[test]
fn nothing_is_filtered_before_the_person_confirms_the_filtered_scope() {
    // §FS-record.7.2: offered, not confirmed, nothing written; confirmed, the newsletter leaves.
    let w = World::declared();
    let news = to_owner(
        "<n1@news.example.com>",
        "news@news.example.com",
        "News",
        "Sale!",
    )
    .header("List-Id", "<news.example.com>");
    w.deliver("INBOX", &news, &super::world::from_now(0));
    let (code, _, asked) = pair(&w, &typed(true, "1", "n"));
    assert_eq!(code, 2, "{asked}");
    assert!(asked.contains("not confirmed; nothing written"), "{asked}");
    assert!(w.messages().is_err(), "still not activated");
    let (code, _, asked) = pair(&w, &typed(true, "2", "y"));
    assert_eq!(code, 0, "{asked}");
    assert_eq!(
        ids(&w.refresh()),
        ["k1"],
        "all delivered mail reads the newsletter"
    );
    // Offered the filtered scope again, the person says no: nothing changes.
    let (code, _, _) = pair(&w, &typed(false, "1", "n"));
    assert_eq!(code, 2);
    assert_eq!(ids(&w.refresh()), ["k1"]);
    // Confirmed, the filtered scope's start date is fixed 30 days back.
    let (code, answer, asked) = pair(&w, &typed(false, "1", "y"));
    assert_eq!(code, 0, "{asked}");
    assert_eq!(answer["scope"]["network"]["selection"], "filtered");
    assert_eq!(answer["scope"]["start_date"], thirty_days_back());
    let file = std::fs::read_to_string(w.d.config_dir().join("mail-me.toml")).unwrap();
    assert!(
        file.contains(&format!("start_date = {}", thirty_days_back())),
        "{file}"
    );
    assert!(w.refresh().is_empty(), "the newsletter is left out: {file}");
}
