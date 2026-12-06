//! Where ephor places a mail row, against the pinned ephor and the mail
//! adapter on the test mail servers. A thread in no label room is direct,
//! answered with no room and `"reasons": []`, so a correspondent no registry
//! row claims lands under `me` by the fallback claim the printer proposed on
//! its source, and in no project's feed once that claim is taken away
//! (§FS-names.3.2, §FS-loop.1.3, §FS-interfaces.2.3). A label the sender
//! applies puts its thread in a room, which `akoe config sources` prints as a
//! registry row claims it; one claim on it places the thread, and every later
//! lead with the label, under the claiming project, even past the supplier's
//! address claim, while the threads with no label, the claiming project's own
//! unlabelled send among them, stay where they were (§FS-names.3.3,
//! §FS-names.3.1, §FS-names.3.4).

use serde_json::{Value, json};

use crate::loop_contract;
use crate::loop_pin;
use crate::loop_world::{OWNER, Options, SUPPLIER, World, from_now, read_json, write_json};

/// A friend whom no registry row claims.
const FRIEND: &str = "ana@example.com";
const O12: &str = "<o12@supplier.example.org>";
const LUNCH: &str = "<lunch@example.com>";
/// The project that sends leads, `--label suppliers` on most of them.
const CROP: &str = "crop-warden";

impl World {
    /// The row titled `title`, which must be listed once, keyed by `mail-me`.
    fn titled(&self, title: &str) -> Value {
        let feed = self.feed();
        let rows: Vec<&Value> = feed.iter().filter(|r| r["title"] == title).collect();
        assert_eq!(rows.len(), 1, "one row titled {title:?}: {feed:?}");
        let row = rows[0].clone();
        assert!(id(&row).starts_with("mail-me:"), "{row}");
        row
    }

    /// Whether `ephor feed <filter> --json` lists the row `id`.
    fn lists(&self, filter: &[&str], id: &str) -> bool {
        let mut args = vec!["feed"];
        args.extend_from_slice(filter);
        let rows = self.json(&args);
        let rows = rows.as_array().expect("the feed is a list");
        rows.iter().any(|r| r["id"] == id)
    }

    /// The conversation Akoe's last `messages` answer for `mail-me` reported
    /// as the row `id`.
    fn answered(&self, id: &str) -> Value {
        let unit = id.strip_prefix("mail-me:").expect("a mail-me row");
        let calls = loop_contract::calls(&self.forge_log());
        let answer = calls
            .into_iter()
            .filter(|c| c.cmd == "messages" && c.request["config"]["account"] == "mail-me")
            .filter_map(|c| c.answer)
            .next_back()
            .expect("ephor asked mail-me");
        let conversations = answer.as_array().expect("messages answers a list");
        let found = conversations.iter().find(|c| c["id"] == unit);
        found
            .cloned()
            .unwrap_or_else(|| panic!("no {unit} in {answer}"))
    }

    /// Edits ephor's registry with `edit`, as the owner edits it.
    fn edit_registry(&self, edit: impl FnOnce(&mut Value)) {
        let path = self.dir().join("workspaces.json");
        let mut registry = read_json(&path);
        edit(&mut registry);
        write_json(&path, &registry);
    }

    /// `akoe send` on `mail-me` as crop-warden under `key` to the supplier,
    /// with `subject`, saying `body`, and `extra` such as `--label`; the row
    /// its conversation will be listed as, once its answer was `accepted`.
    fn send_lead(&mut self, key: &str, subject: &str, body: &str, extra: &[&str]) -> String {
        let file = self.dir().join(format!("{key}.txt"));
        std::fs::write(&file, body).unwrap();
        self.content(subject);
        self.content(body);
        let mut args = vec!["send", "--account", "mail-me", "--as", CROP, "--key", key];
        args.extend(["--to", SUPPLIER, "--subject", subject]);
        args.extend(["--body-file", file.to_str().unwrap()]);
        args.extend_from_slice(extra);
        let (code, sent) = self.akoe(&args);
        assert_eq!((code, &sent["outcome"]), (0, &json!("accepted")), "{sent}");
        format!("mail-me:{}", sent["conversation"].as_str().unwrap())
    }

    /// The `Message-ID` of the last mail the SMTP server took.
    fn last_message_id(&self) -> String {
        let submitted = self.peers.smtp.submissions();
        let data = String::from_utf8_lossy(&submitted.last().unwrap().data).into_owned();
        let id = data.lines().find_map(|l| l.strip_prefix("Message-ID: "));
        id.expect("the mail carries its Message-ID")
            .trim()
            .to_owned()
    }
}

#[test]
fn a_mail_no_project_claims_lands_under_me_by_its_fallback_claim() {
    let Some(ephor) = loop_pin::ephor("loop_placement fallback") else {
        return;
    };
    let mut w = World::new(ephor);
    // §FS-interfaces.2.3: `me`'s row carries the fallback claim the printer proposed.
    let proposed = w.proposal["fallback_sources"]["me"].clone();
    assert!(proposed.to_string().contains("\"mail-me\""), "{proposed}");
    let at = "2026-12-01T09:00:00Z";
    w.deliver_from(FRIEND, LUNCH, "Sunday", "Lunch at noon?", None, at);
    let at = "2026-12-01T09:05:00Z";
    w.deliver(O12, "Order 12", "Can you confirm order 12?", None, at);
    w.refreshed();
    let (lunch, order) = (w.titled("Sunday"), w.titled("Order 12"));
    // §FS-names.3.2: in no label room, the friend's thread names nothing a row claims.
    let answered = w.answered(id(&lunch));
    assert!(answered.get("room").is_none(), "{answered}");
    assert_eq!(answered["reasons"], json!([]), "{answered}");
    assert_eq!(lunch["project"], "me", "the fallback claim: {lunch}");
    assert_eq!(lunch["needs_response"], true, "{lunch}");
    assert_eq!(order["project"], "supplier", "the address claim: {order}");
    assert!(w.lists(&["--project", "me"], id(&lunch)));
    assert!(!w.lists(&["--project", "me"], id(&order)));
    assert!(!w.lists(&["--unattributed"], id(&lunch)));

    // Without the claim the friend's row is in no project's feed; the supplier's stays.
    w.edit_registry(|r| {
        let me = registry_row(r, "me").as_object_mut().unwrap();
        me.remove("fallback_sources");
    });
    w.refreshed();
    assert!(w.lists(&["--unattributed"], id(&lunch)), "{:?}", w.feed());
    assert!(!w.lists(&["--project", "me"], id(&lunch)));
    assert_eq!(w.titled("Order 12")["project"], "supplier");

    // Pasted back as proposed, the row is under `me` again, answered the same.
    w.edit_registry(|r| registry_row(r, "me")["fallback_sources"] = proposed);
    w.refreshed();
    let again = w.titled("Sunday");
    assert_eq!(again["project"], "me", "{again}");
    assert_eq!(again["raw"], lunch["raw"], "Akoe answered the same");
    assert!(w.check() > 0);
}

#[test]
fn a_claim_on_a_label_room_places_its_threads_and_leaves_the_rest() {
    let Some(ephor) = loop_pin::ephor("loop_placement label") else {
        return;
    };
    let options = Options {
        senders: &[CROP],
        ..Options::default()
    };
    let mut w = World::with(ephor, options);
    let at = "2026-12-01T09:00:00Z";
    w.deliver(O12, "Order 12", "Can you confirm order 12?", None, at);
    let at = "2026-12-01T09:05:00Z";
    w.deliver_from(FRIEND, LUNCH, "Sunday", "Lunch at noon?", None, at);
    // §FS-names.3.4: crop-warden's lead 11 carries no label, so how it started places nothing.
    let row11 = w.send_lead("lead-11", "Lead 11", "Can you quote 10 crates?", &[]);
    w.refresh_until("lead 11's row", |w| w.row(&row11).is_some());
    let unlabelled = [w.titled("Order 12"), w.titled("Sunday"), w.listed(&row11)];
    let homes: Vec<&Value> = unlabelled.iter().map(|r| &r["project"]).collect();
    assert_eq!(homes, [&json!("supplier"), &json!("me"), &json!("me")]);

    // §FS-names.3.3: lead 12's first mail carries --label suppliers; the reply carries none.
    let label = ["--label", "suppliers"];
    let row12 = w.send_lead("lead-12", "Lead 12", "Can you quote 40 crates?", &label);
    let id12 = w.last_message_id();
    let at = from_now(60);
    w.deliver(
        "<q1@supplier.example.org>",
        "Re: Lead 12",
        "4 a crate.",
        Some(&id12),
        &at,
    );
    w.refreshed();
    let room = format!("mail:{OWNER}/label/suppliers");
    let before = w.listed(&row12);
    assert_eq!(w.answered(&row12)["room"], room, "{before}");
    // No row claims the room yet: the supplier's address places the reply's thread.
    assert_eq!(before["project"], "supplier", "{before}");

    // §FS-loop.1.3: the room is printed as a registry row claims it, and pasted.
    let printed = w.akoe_json(&["config", "sources"]);
    let seen = json!([{"room": room, "accounts": ["mail-me"]}]);
    assert_eq!(printed["rooms_seen"], seen);
    std::fs::create_dir_all(w.dir().join(CROP)).unwrap();
    w.edit_registry(|r| {
        let mut row = registry_row(r, "supplier").clone();
        row["id"] = json!(CROP);
        row["display_name"] = json!(CROP);
        row["root"] = json!(w.dir().join(CROP));
        row.as_object_mut().unwrap().remove("addresses");
        row["rooms"] = json!([printed["rooms_seen"][0]["room"]]);
        r["projects"].as_array_mut().unwrap().push(row);
    });
    let mut status = w.status();
    status["projects"][CROP] = json!({"providers": []});
    w.configure(status);
    w.refreshed();
    // §FS-names.3.1: the claim on the room places the thread, past the address claim.
    let after = w.listed(&row12);
    assert_eq!(after["project"], CROP, "the room claim: {after}");
    assert!(w.lists(&["--project", CROP], &row12));
    // The unlabelled threads stay where they were, answered the same.
    for was in &unlabelled {
        let now = w.listed(id(was));
        assert_eq!(
            (&now["project"], &now["raw"]),
            (&was["project"], &was["raw"])
        );
        assert!(w.answered(id(was)).get("room").is_none(), "{now}");
        assert!(!w.lists(&["--project", CROP], id(was)));
    }

    // The next lead with the label lands there with no registry edit.
    let row13 = w.send_lead("lead-13", "Lead 13", "Can you quote 20 crates?", &label);
    w.refresh_until("lead 13's row", |w| w.row(&row13).is_some());
    assert_eq!(w.answered(&row13)["room"], room);
    assert_eq!(w.listed(&row13)["project"], CROP);
    assert_eq!(w.listed(id(&unlabelled[0]))["project"], "supplier");
    assert!(w.check() > 0);
}

/// A feed row's id.
fn id(row: &Value) -> &str {
    row["id"].as_str().expect("a row has an id")
}

/// The registry row `id`.
fn registry_row<'a>(registry: &'a mut Value, id: &str) -> &'a mut Value {
    let rows = registry["projects"].as_array_mut().unwrap();
    rows.iter_mut().find(|r| r["id"] == id).unwrap()
}
